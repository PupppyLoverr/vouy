//! Whole sequences built from media and texts. Each command is tried on a copy of the project first, so its ids are known to the next one.

use crate::kit::{expr, keys, map, words};
use crate::titles::value;
use crate::{Asset, Kind};
use vv_core::edit::NewClip;
use vv_core::edit::{CaptionLine, Command, Target};
use vv_core::model::{MediaItem, MediaKind, SequenceSettings, Speed, Track};
use vv_core::{Content, Ease, Editor, Id, Outcome, ParamMap, Project, TrackKind};

type Field = (&'static str, &'static str, &'static str);

struct Template {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    tags: &'static str,
    /// About how long it is without media. Some follow the number of pictures or the length of the sound.
    seconds: f64,
    fields: &'static [Field],
    build: fn(&mut Build),
}

const fn t(
    id: &'static str,
    name: &'static str,
    category: &'static str,
    tags: &'static str,
    seconds: f64,
    fields: &'static [Field],
    build: fn(&mut Build),
) -> Template {
    Template { id, name, category, tags, seconds, fields, build }
}

struct Build<'a> {
    ed: Editor,
    cmds: Vec<Command>,
    seq: Id,
    w: f64,
    h: f64,
    u: f64,
    fps: f64,
    pictures: Vec<MediaItem>,
    sounds: Vec<MediaItem>,
    get: &'a dyn Fn(&str) -> String,
    /// Colours for scenes without media.
    palette: [&'static str; 4],
    /// How often each picture was used, so that its next use shows another part.
    used: Vec<usize>,
}

impl Build<'_> {
    fn f(&self, seconds: f64) -> i64 {
        (seconds * self.fps).round() as i64
    }

    fn text(&self, key: &str) -> String {
        (self.get)(key)
    }

    fn lines(&self, key: &str, most: usize) -> Vec<String> {
        self.text(key).split(['\n', '|']).map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).take(most).collect()
    }

    fn vertical(&self) -> bool {
        self.h > self.w * 1.2
    }

    /// Runs a command on the copy and keeps it when it works.
    fn run(&mut self, c: Command) -> Option<Outcome> {
        let o = self.ed.apply(c.clone()).ok()?;
        self.cmds.push(c);
        Some(o)
    }

    fn track(&mut self, kind: TrackKind, n: usize) -> Id {
        loop {
            let have = self.ed.project().sequence(self.seq).and_then(|s| s.tracks_of(kind).nth(n).map(|t| t.id));
            if let Some(id) = have {
                return id;
            }
            if self.run(Command::AddTrack { sequence: self.seq, kind, name: None, index: None, role: None }).is_none() {
                return 0;
            }
        }
    }

    fn clip(&mut self, track: usize, clip: NewClip) -> Option<Id> {
        let track = self.track(TrackKind::Video, track);
        self.run(Command::AddClip { track, clip: Box::new(clip), placement: Default::default() })?.created.first().copied()
    }

    /// The lowest track with nothing on it or above it during these frames. Titles take as many tracks as they need.
    fn over(&self, start: i64, len: i64) -> usize {
        let Some(s) = self.ed.project().sequence(self.seq) else { return 0 };
        let used = |t: &Track| t.clips.iter().any(|c| c.start < start + len && c.end() > start);
        s.tracks_of(TrackKind::Video).enumerate().filter(|(_, t)| used(t)).map(|(i, _)| i + 1).max().unwrap_or(0)
    }

    fn generator(&mut self, track: usize, name: &str, kind: &str, params: ParamMap, transform: ParamMap, start: i64, len: i64) -> Option<Id> {
        self.clip(
            track,
            NewClip { name: name.into(), duration: Some(len.max(1)), params, transform, ..NewClip::new(Content::Generator { kind: kind.into() }, start) },
        )
    }

    /// Where in the source to begin so that `need` seconds fit. The best shots come first, and a second use shows another part.
    fn source_in(&self, m: &MediaItem, need: f64, turn: usize) -> f64 {
        let spare = (m.info.duration - need).max(0.0);
        let shots = m.analysis.as_ref().map(|a| a.shots.clone()).unwrap_or_default();
        let mut long: Vec<_> = shots.iter().filter(|s| s.end - s.start >= need).collect();
        long.sort_by(|a, b| b.score.total_cmp(&a.score));
        if let Some(s) = long.get(turn) {
            return (s.start + (s.end - s.start - need) / 2.0).min(spare);
        }
        spare * ((turn as f64 * 0.618 + 0.25) % 1.0)
    }

    /// Fills a span with picture `i`, or with a drawn scene when there is no media. Returns the last clip.
    fn shot(&mut self, track: usize, i: usize, start: i64, len: i64) -> Option<Id> {
        self.shot_with(track, i, start, len, map! { fit: "fill" })
    }

    fn shot_with(&mut self, track: usize, i: usize, start: i64, len: i64, transform: ParamMap) -> Option<Id> {
        if self.pictures.is_empty() {
            return self.scene(track, i, start, len, transform);
        }
        let i = i % self.pictures.len();
        let (m, turn) = (self.pictures[i].clone(), self.used[i]);
        self.used[i] += 1;
        let clip = |start, len, src_in, speed| NewClip {
            duration: Some(len),
            src_in,
            transform: transform.clone(),
            speed,
            ..NewClip::new(Content::Media { media: m.id }, start)
        };
        if m.kind == MediaKind::Image {
            return self.clip(track, clip(start, len, 0.0, None));
        }
        let need = len as f64 / self.fps;
        let has = m.info.duration.max(1.0 / self.fps);
        if has >= need + 0.02 {
            let at = self.source_in(&m, need, turn);
            return self.clip(track, clip(start, len, at, None));
        }
        // A source that is a little short plays slower, a very short one repeats.
        let rate = has / (need + 0.04);
        if rate >= 0.5 {
            return self.clip(track, clip(start, len, 0.0, Some(Speed { rate, ..Default::default() })));
        }
        let piece = ((has * self.fps).floor() as i64).max(1);
        let (mut at, mut last) = (start, None);
        while at < start + len {
            let n = piece.min(start + len - at);
            last = self.clip(track, clip(at, n, 0.0, None)).or(last);
            at += n;
        }
        last
    }

    /// A drawn background that stands in for a picture.
    fn scene(&mut self, track: usize, i: usize, start: i64, len: i64, mut transform: ParamMap) -> Option<Id> {
        transform.remove("fit");
        let [a, b, c, d] = self.palette;
        let u = self.u;
        let seed = i as f64 * 3.0 + 1.0;
        let (kind, params) = match i % 6 {
            0 => ("mesh", map! { color: a, color2: b, color3: c, color4: d, speed: 0.5, seed: seed }),
            1 => ("noise", map! { color: d, color2: a, scale: 2.4, detail: 5.0, speed: 0.35, warp: 1.1, seed: seed }),
            2 => ("gradient", map! { shape: "radial", color: b, color2: d, spread: 0.9, center: [0.68, 0.34] }),
            3 => ("grid", map! { style: "perspective", color: c, background: d, size: 90.0 * u, width: 2.0 * u, speed: 0.4 }),
            4 => ("mesh", map! { color: c, color2: d, color3: a, color4: b, speed: 0.7, scale: 1.5, seed: seed + 5.0 }),
            _ => ("starfield", map! { color: "#ffffff", background: d, speed: 0.6, size: 2.0, streak: 0.4, seed: seed }),
        };
        self.generator(track, "Scene", kind, params, transform, start, len)
    }

    /// Puts a library title on the tracks from `track` up.
    fn title(&mut self, track: usize, id: &str, start: i64, len: i64, values: &[(&str, &str)]) -> Vec<Id> {
        let values: Vec<(String, String)> = values.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let id = format!("title/{id}");
        let Some(mut layers) = crate::titles::title(&id, self.ed.project(), self.seq, len, &values) else { return vec![] };
        if let Some(made) = crate::titles::made(&id, self.ed.project(), self.seq, len, &values) {
            crate::titles::remember(&mut layers, &made);
        }
        let mut ids = vec![];
        for l in layers {
            let mut c = l.clip;
            c.start += start;
            ids.extend(self.clip(track + l.track, c));
        }
        if ids.len() > 1 {
            self.run(Command::Group { ids: ids.clone() });
        }
        ids
    }

    fn motion(&mut self, clip: Option<Id>, id: &str) {
        let Some(clip) = clip else { return };
        for c in crate::motion::motion(&format!("motion/{id}"), self.ed.project(), clip).unwrap_or_default() {
            self.run(c);
        }
    }

    fn effect(&mut self, clip: Option<Id>, kind: &str, params: ParamMap) {
        if let Some(id) = clip {
            self.run(Command::AddEffect { target: Target::Clip { id }, kind: kind.into(), params, index: None });
        }
    }

    /// A look over everything below, on an adjustment layer.
    fn look(&mut self, id: &str, start: i64, len: i64) {
        let track = self.over(start, len);
        let c = self.clip(track, NewClip { name: "Look".into(), duration: Some(len), ..NewClip::new(Content::Adjustment, start) });
        for (kind, params) in crate::looks::look(&format!("look/{id}")).unwrap_or_default() {
            self.effect(c, &kind, params);
        }
    }

    /// A transition preset between two clips that touch, or at one end.
    fn cut(&mut self, track: usize, left: Option<Id>, right: Option<Id>, preset: &str) {
        let Some((kind, params, length)) = crate::transitions::transition(&format!("transition/{preset}")) else { return };
        let duration = ((length as f64 / 30.0 * self.fps).round() as i64).max(1);
        let track = self.track(TrackKind::Video, track);
        self.run(Command::AddTransition { track, kind, left, right, duration, align: Default::default(), ease: None, params });
        if let (Some(right), Some(sound)) = (right, crate::transitions::sound(&format!("transition/{preset}"))) {
            let at = self.ed.project().find_clip(right).map(|c| c.2.start);
            if let Some(at) = at {
                self.sound_mark(at, &sound);
            }
        }
    }

    /// Notes which library sound fits a moment. Sounds are files, so placing them is up to the app.
    fn sound_mark(&mut self, frame: i64, sound: &str) {
        let name = crate::asset(sound).map_or("Sound", |a| a.name.as_str());
        self.run(Command::AddMarker { sequence: self.seq, frame, name: format!("Sound: {name}"), note: sound.into(), color: 3, duration: 0 });
    }

    /// The first sound file from the start to the end, repeated when it is too short.
    fn music(&mut self, len: i64) {
        let Some(m) = self.sounds.first().cloned() else { return };
        let track = self.track(TrackKind::Audio, 0);
        let whole = ((m.info.duration * self.fps).floor() as i64).max(1);
        let (mut at, mut last) = (0, None);
        while at < len {
            let n = whole.min(len - at);
            let c = NewClip { duration: Some(n), ..NewClip::new(Content::Media { media: m.id }, at) };
            last = self.run(Command::AddClip { track, clip: Box::new(c), placement: Default::default() }).and_then(|o| o.created.first().copied()).or(last);
            at += n;
        }
        if let Some(clip) = last {
            let fade = self.f(1.5).min(len / 3) as f64;
            self.run(Command::SetParam { clip, path: "audio.fade_out".into(), value: fade.into() });
        }
    }

    /// The nearest beat of the music, when it was analysed and one is close.
    fn beat(&self, frame: i64) -> i64 {
        let Some(a) = self.sounds.first().and_then(|m| m.analysis.as_ref()) else { return frame };
        let near = a.beats.iter().map(|b| self.f(*b)).min_by_key(|b| (b - frame).abs());
        near.filter(|b| (b - frame).abs() <= self.f(0.4)).unwrap_or(frame)
    }

    /// Cut points from lengths in seconds, moved onto beats. One more than there are lengths.
    fn cuts(&self, start: i64, lengths: &[f64]) -> Vec<i64> {
        let mut out = vec![start];
        let mut t = start as f64;
        for l in lengths {
            t += l * self.fps;
            let last = out[out.len() - 1];
            out.push(self.beat(t.round() as i64).max(last + self.f(0.2).max(1)));
        }
        out
    }

    fn black(&mut self, track: usize, start: i64, len: i64) -> Option<Id> {
        self.generator(track, "Black", "solid", map! { color: "#000000" }, map! {}, start, len)
    }

    /// Bars above and below for a wide picture. Only where the frame is wide enough.
    fn bars(&mut self, track: usize, start: i64, len: i64) {
        if self.w < self.h * 1.5 {
            return;
        }
        let bar = ((self.h - self.w / 2.39) / 2.0).max(0.0);
        if bar < 4.0 {
            return;
        }
        for (i, side) in [-1.0, 1.0].into_iter().enumerate() {
            let p = map! { color: "#000000", size: [self.w + 4.0, bar] };
            self.generator(track + i, "Wide bar", "rectangle", p, map! { position: [0.0, side * (self.h - bar) / 2.0] }, start, len);
        }
    }

    /// Fades the end of a clip.
    fn out(&mut self, clip: Option<Id>, seconds: f64) {
        let Some(id) = clip else { return };
        let Some(len) = self.ed.project().find_clip(id).map(|c| c.2.duration) else { return };
        let n = self.f(seconds).clamp(1, (len / 2).max(1));
        for (t, v) in [((len - 1 - n).max(0), 100.0), ((len - 1).max(1), 0.0)] {
            self.run(Command::SetKey { clip: id, path: "transform.opacity".into(), frame: t, value: v.into(), ease: Some(Ease::EaseInOut) });
        }
    }

    fn section(&mut self, frame: i64, name: &str) {
        self.run(Command::AddMarker { sequence: self.seq, frame, name: name.into(), note: String::new(), color: 0, duration: 0 });
    }
}

static TEMPLATES: &[Template] = &[
    t(
        "cinematic-trailer",
        "Cinematic trailer",
        "Film",
        "movie teaser epic dramatic action",
        38.0,
        &[
            ("lines", "Lines between the shots, one per line", "Some places remember\nEvery storm leaves a name\nThis winter, it returns"),
            ("title", "Title", "The last harbour"),
            ("date", "Last line", "In cinemas 12 December"),
        ],
        |b| {
            b.palette = ["#2b4a63", "#c9743a", "#12313f", "#05080c"];
            let lines = b.lines("lines", 5);
            let mut at = 0;
            let mut shot = 0;
            let n = lines.len().max(1);
            // Every act has a card and then shots that get shorter.
            for (act, line) in lines.iter().enumerate() {
                let card = b.f(2.4);
                b.title(1, "trailer-line", at, card, &[("text", line)]);
                b.sound_mark(at, if act == 0 { "sound/boom-low" } else { "sound/impact-cinematic" });
                at += card;
                let k = act as f64 / n as f64;
                let count = 3 + act * 2;
                let lengths: Vec<f64> = (0..count).map(|i| (2.4 - 1.5 * k) * (1.0 - 0.35 * i as f64 / count as f64)).collect();
                let cuts = b.cuts(at, &lengths);
                for (i, w) in cuts.windows(2).enumerate() {
                    let c = b.shot(0, shot, w[0], w[1] - w[0]);
                    b.motion(c, ["slow-push-in", "drift-left", "slow-pull-out", "handheld"][(shot + act) % 4]);
                    if i == 0 {
                        b.cut(0, None, c, "dip-to-black");
                    }
                    shot += 1;
                }
                at = cuts[cuts.len() - 1];
            }
            let shots_end = at;
            b.sound_mark((at - b.f(4.0)).max(0), "sound/riser-tension");
            let hold = b.f(1.0);
            b.black(0, at, hold);
            at += hold;
            b.sound_mark(at, "sound/braam-classic");
            let len = b.f(6.5);
            let (title, date) = (b.text("title"), b.text("date"));
            b.title(0, "cinema-glow", at, len, &[("title", &title), ("subtitle", &date), ("color", "#9fc6e8")]);
            at += len;
            b.look("teal-orange", 0, shots_end);
            b.bars(b.over(0, shots_end), 0, shots_end);
            b.music(at);
        },
    ),
    t(
        "documentary-opener",
        "Documentary opener",
        "Film",
        "nature history narration calm interview",
        30.0,
        &[
            ("place", "Place", "Northern Norway"),
            ("date", "Date", "Late winter"),
            ("quote", "Opening line", "Nobody comes here by accident."),
            ("name", "Person", "Ingrid Solheim"),
            ("role", "Role", "Lighthouse keeper"),
            ("title", "Title", "Keeper of the light"),
        ],
        |b| {
            b.palette = ["#3f5a5e", "#8c7a5b", "#1f3438", "#0a0f11"];
            let cuts = b.cuts(0, &[6.0, 6.0, 6.5, 5.5]);
            let moves = ["slow-push-in", "drift-right", "slow-pull-out", "ken-burns-up"];
            let mut last = None;
            for (i, w) in cuts.windows(2).enumerate() {
                let c = b.shot(0, i, w[0], w[1] - w[0]);
                b.motion(c, moves[i]);
                if i == 1 {
                    b.effect(c, "color", map! { exposure: -0.5 });
                }
                if i > 0 {
                    b.cut(0, last, c, "soft-dissolve");
                } else {
                    b.cut(0, None, c, "dip-to-black");
                }
                last = c;
            }
            let (place, date, quote, name, role, title) = (b.text("place"), b.text("date"), b.text("quote"), b.text("name"), b.text("role"), b.text("title"));
            let (one, two) = (b.f(1.0), b.f(0.8));
            b.title(1, "place-and-date", cuts[0] + one, cuts[1] - cuts[0] - one - two, &[("place", &place), ("date", &date)]);
            b.title(1, "quote-side", cuts[1] + two, cuts[2] - cuts[1] - two * 2, &[("quote", &quote)]);
            b.title(1, "lower-third-serif", cuts[2] + one, cuts[3] - cuts[2] - one * 2, &[("name", &name), ("role", &role)]);
            let end = cuts[4];
            let len = b.f(6.0);
            let c = b.shot(0, 4, end, len);
            b.motion(c, "slow-push-in");
            b.cut(0, last, c, "long-dissolve");
            b.effect(c, "color", map! { exposure: -0.9 });
            b.out(c, 1.2);
            b.title(1, "title-elegant", end + b.f(0.8), len - b.f(0.9), &[("title", &title), ("subtitle", "")]);
            b.look("documentary", 0, end + len);
            b.sound_mark(0, "sound/wind");
            b.music(end + len);
        },
    ),
    t(
        "product-launch",
        "Product launch",
        "Business",
        "advert commercial technology reveal shop",
        27.0,
        &[
            ("name", "Product", "Halo lamp"),
            ("tagline", "Tagline", "Light that follows your day"),
            ("features", "Features, one per line", "Warm at night\nBright by noon\nSilent touch dial"),
            ("number", "Number", "40"),
            ("suffix", "After the number", " h"),
            ("label", "What the number means", "on one charge"),
            ("price", "Price", "$129"),
            ("color", "Colour", "#ffb347"),
        ],
        |b| {
            b.palette = ["#ffb347", "#ff6f61", "#2a2438", "#101014"];
            let color = b.text("color");
            let (name, tagline, number, suffix, label, price) =
                (b.text("name"), b.text("tagline"), b.text("number"), b.text("suffix"), b.text("label"), b.text("price"));
            let open = b.f(4.0);
            b.title(0, "opener-gradient", 0, open, &[("title", &name), ("subtitle", &tagline), ("color", &color)]);
            b.sound_mark(0, "sound/riser-synth");
            let features = b.lines("features", 5);
            let mut at = open;
            let mut last = None;
            for (i, f) in features.iter().enumerate() {
                let end = b.beat(at + b.f(3.0));
                let c = b.shot(0, i, at, end - at);
                b.motion(c, ["push-in", "drift-left", "slow-pull-out"][i % 3]);
                b.effect(c, "color", map! { exposure: -0.4 });
                if i > 0 {
                    b.cut(0, last, c, ["push-left", "soft-zoom", "push-up"][i % 3]);
                }
                b.title(1, "title-centred", at + b.f(0.3), end - at - b.f(0.4), &[("title", f), ("subtitle", "")]);
                b.sound_mark(at, "sound/whoosh-soft");
                (at, last) = (end, c);
            }
            let len = b.f(4.5);
            let c = b.shot(0, features.len(), at, len);
            b.motion(c, "slow-push-in");
            b.cut(0, last, c, "blur-through");
            b.effect(c, "gaussian_blur", map! { radius: 26.0 * b.u });
            b.effect(c, "color", map! { exposure: -0.8 });
            b.title(1, "stat-number", at + b.f(0.2), len - b.f(0.3), &[("value", &number), ("suffix", &suffix), ("label", &label), ("color", &color)]);
            at += len;
            let len = b.f(4.5);
            let c2 = b.shot(0, features.len() + 1, at, len);
            b.motion(c2, "slow-push-in");
            b.cut(0, c, c2, "soft-zoom");
            b.title(1, "price-card", at + b.f(0.4), len - b.f(0.5), &[("name", &name), ("price", &price), ("before", ""), ("color", "#17181c")]);
            at += len;
            b.look("clean-commercial", open, at - open);
            let len = b.f(4.0);
            b.title(0, "end-thanks", at, len, &[("title", &name), ("handle", &tagline), ("color", &color), ("color2", "#101014")]);
            b.sound_mark(at, "sound/impact-deep");
            b.music(at + len);
        },
    ),
    t(
        "travel-montage",
        "Travel montage",
        "Travel",
        "holiday trip vlog fast music beat",
        30.0,
        &[
            ("title", "Title", "Ten days in Portugal"),
            ("places", "Places, one per line", "Lisbon\nSintra\nPorto\nThe Douro valley"),
            ("ending", "Last line", "See you out there"),
            ("color", "Colour", "#ffd166"),
        ],
        |b| {
            b.palette = ["#ff8a5c", "#ffd166", "#118ab2", "#073b4c"];
            let color = b.text("color");
            let places = b.lines("places", 8);
            let open = b.beat(b.f(3.6));
            let c = b.shot(0, 0, 0, open);
            b.motion(c, "slow-push-in");
            b.effect(c, "color", map! { exposure: -0.5 });
            let title = b.text("title");
            b.title(1, "title-handwritten", b.f(0.3), open - b.f(0.4), &[("title", &title), ("color", &color)]);
            let (mut at, mut last, mut shot) = (open, c, 1);
            let ways = ["whip-left", "soft-zoom", "whip-up", "warm-leak", "whip-right", "quarter-spin"];
            for (i, p) in places.iter().enumerate() {
                let cuts = b.cuts(at, &[2.2, 1.0, 0.8, 0.8]);
                for (j, w) in cuts.windows(2).enumerate() {
                    let c = b.shot(0, shot, w[0], w[1] - w[0]);
                    b.motion(c, ["ken-burns-right", "push-in", "drift-left", "handheld"][(j + i) % 4]);
                    if j == 0 {
                        b.effect(c, "color", map! { exposure: -0.4 });
                        b.cut(0, last, c, ways[i % ways.len()]);
                    }
                    last = c;
                    shot += 1;
                }
                b.title(1, "place-name", cuts[0] + b.f(0.15), cuts[1] - cuts[0] - b.f(0.15), &[("place", p), ("detail", ""), ("color", &color)]);
                at = cuts[4];
            }
            let len = b.f(4.0);
            let c = b.shot(0, shot, at, len);
            b.motion(c, "slow-pull-out");
            b.cut(0, last, c, "warm-leak");
            b.effect(c, "color", map! { exposure: -0.5 });
            b.out(c, 1.0);
            let ending = b.text("ending");
            b.title(1, "title-handwritten", at + b.f(0.4), len - b.f(0.5), &[("title", &ending), ("color", &color)]);
            b.look("golden-hour", 0, at + len);
            b.music(at + len);
        },
    ),
    t(
        "vertical-hook",
        "Vertical hook",
        "Social",
        "short reel tiktok story shorts fast hook",
        15.0,
        &[
            ("hook", "Hook", "You are doing this wrong"),
            ("points", "Points, one per line", "Start with the light\nThen move the camera\nCut on the beat"),
            ("handle", "Handle", "@studionotes"),
            ("color", "Colour", "#ffe11a"),
        ],
        |b| {
            b.palette = ["#6c2bd9", "#ff4f7b", "#1b1035", "#0a0713"];
            let color = b.text("color");
            let (hook, handle) = (b.text("hook"), b.text("handle"));
            let open = b.beat(b.f(2.2));
            let c = b.shot(0, 0, 0, open);
            b.motion(c, "snap-push-in");
            b.title(1, "kinetic-words", 0, open, &[("text", &hook), ("color", &color)]);
            b.sound_mark(0, "sound/impact-deep");
            let points = b.lines("points", 6);
            let (mut at, mut last) = (open, c);
            for (i, p) in points.iter().enumerate() {
                let end = b.beat(at + b.f(3.0));
                let mid = b.beat(at + (end - at) / 2).clamp(at + 2, (end - 2).max(at + 2));
                let one = b.shot(0, i * 2 + 1, at, mid - at);
                b.motion(one, "push-in");
                let two = b.shot(0, i * 2 + 2, mid, end - mid);
                b.motion(two, "slow-pull-out");
                b.cut(0, last, one, ["whip-up", "punch-in", "glitch-cut"][i % 3]);
                let step = format!("{}", i + 1);
                b.title(1, "step", at + b.f(0.15), end - at - b.f(0.2), &[("step", &step), ("text", p), ("color", &color)]);
                b.sound_mark(at + b.f(0.2), "sound/pop-soft");
                (at, last) = (end, two);
            }
            let len = b.f(3.2);
            let c = b.shot(0, points.len() * 2 + 1, at, len);
            b.effect(c, "gaussian_blur", map! { radius: 30.0 * b.u });
            b.effect(c, "color", map! { exposure: -0.7 });
            b.cut(0, last, c, "punch-in");
            b.title(1, "social-handle", at + b.f(0.2), len - b.f(0.2), &[("handle", &handle), ("detail", "Follow for more"), ("color", &color)]);
            let end = at + len;
            let mut p = map! { style: "bar", color: color.as_str(), track: "#ffffff30", size: [b.w, 10.0 * b.u] };
            p.insert("progress".into(), keys(&[(0, 0.0, Ease::Linear), (end - 1, 1.0, Ease::Linear)]));
            b.generator(b.over(0, end), "Progress", "progress", p, map! { position: [0.0, -b.h / 2.0 + 5.0 * b.u] }, 0, end);
            b.music(end);
        },
    ),
    t(
        "podcast-clip",
        "Podcast clip with waveform",
        "Social",
        "audio sound interview talk radio captions",
        30.0,
        &[
            ("show", "Show", "The Slow Radio Hour"),
            ("title", "Episode", "Why we stopped rushing"),
            ("name", "Speaker", "Dele Adeyemi"),
            ("role", "Role", "Host"),
            ("color", "Colour", "#ff9f5a"),
        ],
        |b| {
            b.palette = ["#ff9f5a", "#7a3cff", "#23153c", "#0d0a16"];
            let color = b.text("color");
            // The voice comes from a sound file, or from a video that has sound.
            if b.sounds.is_empty()
                && let Some(m) = b.pictures.iter().find(|m| m.info.has_audio && m.kind == MediaKind::Video).cloned()
            {
                b.sounds.push(m);
            }
            let len = b.sounds.first().map_or(b.f(30.0), |m| b.f(m.info.duration.clamp(2.0, 90.0) - 0.05));
            let back = b.shot(0, 0, 0, len);
            b.motion(back, "slow-push-in");
            b.effect(back, "gaussian_blur", map! { radius: 60.0 * b.u });
            b.effect(back, "color", map! { exposure: -0.9, saturation: 10.0 });
            let (u, tall) = (b.u, b.vertical());
            let card = if tall { b.w * 0.62 } else { b.h * 0.42 };
            let at = if tall { [0.0, -b.h * 0.18] } else { [-b.w * 0.5 + b.w * 0.09 + card / 2.0, -b.h * 0.06] };
            let mut t = map! { position: at, corner_radius: 40.0 * u };
            if b.pictures.is_empty() {
                let p = map! { color: color.as_str(), size: [card, card], radius: 40.0 * u };
                b.generator(1, "Cover", "rectangle", p, map! { position: at }, 0, len);
                let named = format!("{} {}", b.text("show"), b.text("title"));
                let first = named.chars().find(|c| c.is_alphanumeric()).unwrap_or('P').to_uppercase().to_string();
                let p = map! { text: first, font: "Syne", weight: 800.0, size: card * 0.62, color: "#17120f", shadow_color: "#00000000" };
                b.generator(2, "Letter", "title", p, map! { position: at }, 0, len);
            } else {
                // A square cut from the middle of the picture.
                let m = &b.pictures[0];
                let (mw, mh) = (m.info.width.max(1) as f64, m.info.height.max(1) as f64);
                let fill = (b.w / mw).max(b.h / mh);
                let (fw, fh) = (mw * fill, mh * fill);
                let k = card / fw.min(fh);
                let (cx, cy) = ((1.0 - fw.min(fh) / fw) * 50.0, (1.0 - fw.min(fh) / fh) * 50.0);
                t.extend(map! { fit: "fill", scale: [k * 100.0, k * 100.0], corner_radius: 40.0 * u / k });
                t.extend(map! { crop_left: cx, crop_right: cx, crop_top: cy, crop_bottom: cy });
                b.shot_with(1, 0, 0, len, t);
            }
            let (x, max) =
                if tall { (-b.w * 0.42, b.w * 0.84) } else { (at[0] + card / 2.0 + b.w * 0.05, b.w * 0.5 - (at[0] + card / 2.0 + b.w * 0.05) - b.w * 0.06) };
            let y = if tall { at[1] + card / 2.0 + 110.0 * u } else { at[1] - card * 0.36 };
            let side = |text: String, font: &'static str, size: f64, y: f64, lines: usize| {
                use crate::stage::text as line;
                let t = line(text, font, size).weight(if size > 60.0 { 700.0 } else { 500.0 }).left().plain().at(x, y).within(max, lines).lead(1.08);
                (t.clone(), t.fit(u))
            };
            let place = |b: &mut Build, (t, f): (crate::stage::Text, crate::stage::Fit), top: f64, track: usize| {
                let get = |_: &str| String::new();
                let s = crate::stage::Stage { w: b.w, h: b.h, u: b.u, fps: b.fps, len, press: 1.0, get: &get, out: vec![] };
                let (p, at) = s.params(&t.at(x, top + f.h / 2.0).enter("rise", "word", 0.8, 0.2), f, len);
                b.generator(track, "Text", "title", p, map! { position: at }, 0, len);
                top + f.h
            };
            let show = side(b.text("show"), "Geist", 34.0, 0.0, 1);
            let title = side(b.text("title"), "Syne", if tall { 84.0 } else { 78.0 }, 0.0, 3);
            let bottom = place(b, show, y, 3);
            let bottom = place(b, title, bottom + 40.0 * u, 4);
            let wave = map! { style: "bars", color: color.as_str(), color2: "#ffffff", size: [max, 130.0 * u], bands: 44.0, smoothing: 0.65 };
            b.generator(5, "Waveform", "waveform", wave, map! { position: [x + max / 2.0, bottom + 120.0 * u] }, 0, len);
            let mut p = map! { style: "bar", color: color.as_str(), track: "#ffffff2e", size: [b.w * 0.84, 8.0 * u] };
            p.insert("progress".into(), keys(&[(0, 0.0, Ease::Linear), (len - 1, 1.0, Ease::Linear)]));
            let low = if tall { b.h * 0.37 } else { b.h * 0.44 };
            b.generator(6, "Progress", "progress", p, map! { position: [0.0, low] }, 0, len);
            let (name, role) = (b.text("name"), b.text("role"));
            let (from, stay) = (b.f(1.0), b.f(5.0).min(len / 2));
            if !tall {
                b.title(b.over(from, stay), "lower-third-minimal", from, stay, &[("name", &name), ("role", &role)]);
            }
            b.captions(len);
            b.music(len);
        },
    ),
    t(
        "photo-slideshow",
        "Photo slideshow",
        "Memories",
        "pictures family wedding album ken burns gentle",
        30.0,
        &[("title", "Title", "Our year"), ("subtitle", "Subtitle", "In pictures"), ("ending", "Last line", "Here is to the next one")],
        |b| {
            b.palette = ["#d8a48f", "#8fb8c9", "#5b4b63", "#241d28"];
            let (title, subtitle, ending) = (b.text("title"), b.text("subtitle"), b.text("ending"));
            let count = if b.pictures.is_empty() { 6 } else { b.pictures.len().clamp(3, 60) };
            let lengths: Vec<f64> = (0..count).map(|i| if i == 0 { 5.0 } else { 4.2 }).collect();
            let cuts = b.cuts(0, &lengths);
            let moves = ["ken-burns-in", "ken-burns-left", "ken-burns-out", "ken-burns-right", "ken-burns-up", "slow-pull-out"];
            let (mut last, mut low) = (None, None);
            for (i, w) in cuts.windows(2).enumerate() {
                let (a, len) = (w[0], w[1] - w[0]);
                let odd = b.pictures.get(i % b.pictures.len().max(1)).is_some_and(|m| {
                    let (mw, mh) = (m.info.width.max(1) as f64, m.info.height.max(1) as f64);
                    (mw / mh / (b.w / b.h)).ln().abs() > 0.35
                });
                // A picture of another shape stands whole in front of a blurred copy of itself.
                let c = b.shot(0, i, a, len);
                if odd {
                    b.effect(c, "gaussian_blur", map! { radius: 50.0 * b.u });
                    b.effect(c, "color", map! { exposure: -0.6 });
                    let f = b.shot_with(1, i, a, len, map! { fit: "fit", scale: [92.0, 92.0] });
                    b.motion(f, "slow-push-in");
                    b.cut(1, low, f, "soft-dissolve");
                    if i == 0 {
                        b.effect(f, "color", map! { exposure: -0.6 });
                    }
                    low = f;
                } else {
                    b.motion(c, moves[i % moves.len()]);
                    if i == 0 {
                        b.effect(c, "color", map! { exposure: -0.6 });
                    }
                    low = None;
                }
                if i == 0 {
                    b.cut(0, None, c, "dip-to-black");
                } else {
                    b.cut(0, last, c, "soft-dissolve");
                }
                last = c;
            }
            b.title(2, "title-elegant", b.f(0.6), cuts[1] - b.f(0.9), &[("title", &title), ("subtitle", &subtitle)]);
            let at = cuts[count];
            let len = b.f(4.5);
            b.title(0, "quote-serif", at, len, &[("quote", &ending), ("author", ""), ("color", "#e9d3a6")]);
            b.look("warm-film", 0, at);
            b.music(at + len);
        },
    ),
    t(
        "quote-reel",
        "Quote reel",
        "Social",
        "inspiration sayings words calm story",
        20.0,
        &[
            (
                "quotes",
                "Quotes, one per line, author after a slash",
                "Slow is smooth and smooth is fast / Old saying\nThe best time to plant a tree was years ago, the next best is now / Proverb\nWell begun is half done / Aristotle",
            ),
            ("handle", "Handle", "@studionotes"),
            ("color", "Colour", "#ffd9a0"),
        ],
        |b| {
            b.palette = ["#31473a", "#7c9885", "#1b2a22", "#0b120e"];
            let (color, handle) = (b.text("color"), b.text("handle"));
            let list = b.lines("quotes", 12);
            let (mut at, mut last) = (0, None);
            for (i, q) in list.iter().enumerate() {
                let (text, author) = q.rsplit_once('/').map_or((q.as_str(), ""), |(a, b)| (a.trim(), b.trim()));
                // About three words a second, plus a moment to look.
                let len = b.f((text.split_whitespace().count() as f64 / 3.0 + 3.0).clamp(4.0, 12.0));
                let c = b.shot(0, i, at, len);
                b.motion(c, ["slow-push-in", "drift-up", "slow-pull-out"][i % 3]);
                b.effect(c, "color", map! { exposure: -0.9, saturation: -10.0 });
                b.effect(c, "gaussian_blur", map! { radius: 8.0 * b.u });
                b.cut(0, last, c, "long-dissolve");
                b.title(1, "quote-serif", at + b.f(0.4), len - b.f(0.6), &[("quote", text), ("author", author), ("color", &color)]);
                (at, last) = (at + len, c);
            }
            let len = b.f(3.0);
            let c = b.shot(0, list.len(), at, len);
            b.effect(c, "color", map! { exposure: -1.1 });
            b.cut(0, last, c, "soft-dissolve");
            b.title(1, "social-handle", at + b.f(0.3), len - b.f(0.3), &[("handle", &handle), ("detail", "Save this for later"), ("color", &color)]);
            b.music(at + len);
        },
    ),
    t(
        "event-recap",
        "Event recap",
        "Business",
        "conference party festival highlights review",
        32.0,
        &[
            ("title", "Event", "Harbour Lights Festival"),
            ("date", "Date and place", "Bergen, June"),
            ("numbers", "Numbers, number: label", "12000: guests\n48: concerts\n3: stages"),
            ("quote", "Quote", "The best weekend of the summer."),
            ("author", "Who said it", "Visitor, day two"),
            ("ending", "Last line", "See you next year"),
            ("color", "Colour", "#f5c86b"),
        ],
        |b| {
            b.palette = ["#f5a65b", "#c2478f", "#3a2a78", "#0c0a1c"];
            let (title, date, numbers, quote, author, ending, color) =
                (b.text("title"), b.text("date"), b.text("numbers"), b.text("quote"), b.text("author"), b.text("ending"), b.text("color"));
            let open = b.beat(b.f(4.0));
            b.title(0, "opener-particles", 0, open, &[("title", &title), ("subtitle", &date), ("color", &color)]);
            b.sound_mark(0, "sound/riser-cymbal");
            let one = b.cuts(open, &[1.8, 1.2, 1.2, 0.8, 0.8, 1.6]);
            let mut last = None;
            let mut shot = 0;
            for (i, w) in one.windows(2).enumerate() {
                let c = b.shot(0, shot, w[0], w[1] - w[0]);
                b.motion(c, ["push-in", "handheld", "drift-left", "snap-push-in"][i % 4]);
                if i > 0 && i % 2 == 0 {
                    b.cut(0, last, c, ["camera-flash", "whip-left"][i / 2 % 2]);
                }
                (last, shot) = (c, shot + 1);
            }
            let at = one[6];
            let len = b.f(5.0);
            let c = b.shot(0, shot, at, len);
            b.effect(c, "gaussian_blur", map! { radius: 24.0 * b.u });
            b.effect(c, "color", map! { exposure: -0.9 });
            b.cut(0, last, c, "blur-through");
            b.title(1, "stat-row", at + b.f(0.3), len - b.f(0.4), &[("text", &numbers), ("color", &color)]);
            let two = b.cuts(at + len, &[1.2, 1.2, 1.2]);
            last = c;
            for (i, w) in two.windows(2).enumerate() {
                shot += 1;
                let c = b.shot(0, shot, w[0], w[1] - w[0]);
                b.motion(c, ["push-in", "drift-right", "pull-out"][i]);
                b.cut(0, last, c, ["whip-right", "camera-flash", "whip-left"][i]);
                last = c;
            }
            let at = two[3];
            let len = b.f(5.0);
            let c = b.shot(0, shot + 1, at, len);
            b.motion(c, "slow-push-in");
            b.effect(c, "color", map! { exposure: -0.5 });
            b.cut(0, last, c, "soft-dissolve");
            b.title(1, "quote-card", at + b.f(0.3), len - b.f(0.5), &[("quote", &quote), ("author", &author), ("color", &color)]);
            b.look("print-film", open, at + len - open);
            let end = at + len;
            let len = b.f(4.0);
            b.title(0, "end-thanks", end, len, &[("title", &ending), ("handle", &title), ("color", &color), ("color2", "#0c0a1c")]);
            b.music(end + len);
        },
    ),
    t(
        "music-visualiser",
        "Music visualiser",
        "Music",
        "song audio spectrum lyric cover track loop",
        45.0,
        &[("title", "Song", "Paper boats"), ("artist", "Artist", "The Late Trains"), ("color", "Colour", "#ff7ad9"), ("color2", "Second colour", "#5ce1ff")],
        |b| {
            b.palette = ["#5b1e8c", "#0f4c75", "#ff7ad9", "#07060f"];
            let (color, color2, title, artist) = (b.text("color"), b.text("color2"), b.text("title"), b.text("artist"));
            let song = b.sounds.first().cloned();
            let len = song.as_ref().map_or(b.f(45.0), |m| b.f(m.info.duration.clamp(2.0, 1800.0) - 0.05));
            let bpm = song.as_ref().and_then(|m| m.analysis.as_ref()?.bpm).filter(|v| (20.0..=300.0).contains(v)).unwrap_or(120.0);
            let u = b.u;
            let back = b.shot(0, 0, 0, len);
            if b.pictures.is_empty() {
                b.effect(back, "color", map! { exposure: -0.5 });
            } else {
                b.effect(back, "gaussian_blur", map! { radius: 50.0 * u });
                b.effect(back, "color", map! { exposure: -1.0, saturation: 14.0 });
            }
            b.effect(back, "punch_zoom", map! { bpm: bpm, amount: 3.0 });
            let dust = map! { preset: "magic", color: color2.as_str(), rate: 36.0, size: 5.0 * u, speed: 50.0 * u, blend: "add" };
            b.generator(1, "Dust", "particles", dust, map! {}, 0, len);
            let d = b.w.min(b.h) * 0.66;
            let y = if b.vertical() { -b.h * 0.08 } else { -b.h * 0.05 };
            let ring = map! { style: "ring", color: color.as_str(), color2: color2.as_str(), size: [d, d], bands: 96.0, smoothing: 0.55 };
            let c = b.generator(2, "Ring", "waveform", ring, map! { position: [0.0, y] }, 0, len);
            b.effect(c, "glow", map! { threshold: 0.2, radius: 50.0 * u, intensity: 0.9 });
            let disc = d * 0.44;
            let mut t = map! { position: [0.0, y] };
            t.insert("scale".into(), expr([100.0, 100.0], format!("value * (1 + 0.05 * beat({bpm:.2}))")));
            b.generator(3, "Disc", "ellipse", map! { color: "#0b0a14e6", size: [disc, disc], stroke: 3.0 * u, stroke_color: "#ffffff50" }, t, 0, len);
            let line = |text: &str, size: f64, weight: f64, color: &str| {
                map! {
                    text: text, font: "Syne", size: size, weight: weight, color: color,
                    wrap: disc * 0.84, line_height: 1.0, shadow_color: "#00000000", anim_in: "blur", anim_by: "all",
                }
            };
            use crate::stage::text as measure;
            let f = measure(title.as_str(), "Syne", 74.0).weight(700.0).within(disc * 0.82, 3).lead(1.0).fit(u);
            let g = measure(artist.as_str(), "Syne", 34.0).weight(400.0).within(disc * 0.8, 2).lead(1.0).fit(u);
            let whole = f.h + 34.0 * u + g.h;
            b.generator(4, "Song", "title", line(&title, f.size, 700.0, "#ffffff"), map! { position: [0.0, y - whole / 2.0 + f.h / 2.0] }, 0, len);
            b.generator(5, "Artist", "title", line(&artist, g.size, 400.0, &color2), map! { position: [0.0, y + whole / 2.0 - g.h / 2.0] }, 0, len);
            let wide = b.w * 0.84;
            let mut p = map! { style: "bar", color: color.as_str(), track: "#ffffff26", size: [wide, 6.0 * u] };
            p.insert("progress".into(), keys(&[(0, 0.0, Ease::Linear), (len - 1, 1.0, Ease::Linear)]));
            b.generator(6, "Progress", "progress", p, map! { position: [0.0, b.h * 0.42] }, 0, len);
            b.music(len);
        },
    ),
    t(
        "tutorial",
        "Tutorial",
        "Education",
        "how to lesson steps guide explain recipe",
        36.0,
        &[
            ("title", "Title", "Fix a flat tyre"),
            ("subtitle", "Subtitle", "In five minutes, with three tools"),
            (
                "steps",
                "Steps, one per line",
                "Lift the wheel off the frame\nPull one side of the tyre over the rim\nFind the hole and patch it\nPump it up and check",
            ),
            ("needs", "What you need, one per line", "Two tyre levers\nA patch kit\nA pump"),
            ("color", "Colour", "#2dbf7f"),
        ],
        |b| {
            b.palette = ["#2dbf7f", "#167a6b", "#0f3d4a", "#0c1a20"];
            let (title, subtitle, needs, color) = (b.text("title"), b.text("subtitle"), b.text("needs"), b.text("color"));
            let steps = b.lines("steps", 20);
            let open = b.f(4.0);
            b.title(0, "opener-grid", 0, open, &[("title", &title), ("subtitle", &subtitle), ("color", &color)]);
            let len = b.f(5.5);
            let c = b.shot(0, 0, open, len);
            b.effect(c, "color", map! { exposure: -0.9 });
            b.effect(c, "gaussian_blur", map! { radius: 18.0 * b.u });
            b.title(1, "list", open + b.f(0.2), len - b.f(0.3), &[("title", "You will need"), ("text", &needs), ("color", &color)]);
            let (mut at, mut last) = (open + len, c);
            for (i, s) in steps.iter().enumerate() {
                let len = b.f((s.split_whitespace().count() as f64 / 2.5 + 3.5).clamp(5.0, 12.0));
                let c = b.shot(0, i + 1, at, len);
                b.motion(c, if i % 2 == 0 { "slow-push-in" } else { "slow-pull-out" });
                b.cut(0, last, c, "push-left");
                b.section(at, &format!("Step {}", i + 1));
                let step = format!("Step {}", i + 1);
                b.title(1, "step", at + b.f(0.5), len - b.f(0.8), &[("step", &step), ("text", s), ("color", &color)]);
                (at, last) = (at + len, c);
            }
            let end = at;
            let len = b.f(4.0);
            b.title(0, "end-thanks", end, len, &[("title", "That is it"), ("handle", &title), ("color", &color), ("color2", "#0c1a20")]);
            // Shows how far along the viewer is.
            let total = end - open;
            let mut p = map! { style: "bar", color: color.as_str(), track: "#ffffff30", size: [b.w, 10.0 * b.u] };
            p.insert("progress".into(), keys(&[(0, 0.0, Ease::Linear), (total - 1, 1.0, Ease::Linear)]));
            b.generator(b.over(open, total), "Progress", "progress", p, map! { position: [0.0, b.h / 2.0 - 5.0 * b.u] }, open, total);
            b.music(end + len);
        },
    ),
    t(
        "before-and-after",
        "Before and after",
        "Business",
        "compare renovation grade makeover split wipe",
        16.0,
        &[
            ("title", "Title", "One week later"),
            ("before", "Before label", "Before"),
            ("after", "After label", "After"),
            ("ending", "Last line", "Book your visit"),
            ("color", "Colour", "#ffffff"),
        ],
        |b| {
            b.palette = ["#8d8478", "#4fa3a5", "#e0a458", "#1a1a1d"];
            let (title, before, after, ending, color) = (b.text("title"), b.text("before"), b.text("after"), b.text("ending"), b.text("color"));
            let open = b.f(3.0);
            let first = b.shot(0, 0, 0, open);
            b.effect(first, "color", map! { exposure: -0.7 });
            b.effect(first, "gaussian_blur", map! { radius: 14.0 * b.u });
            b.title(1, "title-centred", 0, open, &[("title", &title), ("subtitle", "")]);
            let len = b.f(8.0);
            // The same source shows on both sides when only one picture is given.
            let one = b.pictures.len() == 1;
            let left = b.shot(0, 0, open, len);
            b.cut(0, first, left, "soft-dissolve");
            if one {
                b.effect(left, "color", map! { saturation: -45.0, contrast: -10.0, exposure: -0.2 });
                b.used[0] -= 1;
            }
            // The upper picture is cut back along with a line that slides over the frame.
            let right = b.shot(1, 1, open, len);
            let (u, w, h) = (b.u, b.w, b.h);
            let marks = [(0.0, 100.0), (0.9, 100.0), (2.6, 50.0), (3.6, 50.0), (5.0, 22.0), (6.4, 78.0), (7.6, 0.0)].map(|(s, v)| (b.f(s), v));
            let line = b.generator(2, "Line", "rectangle", map! { color: color.as_str(), size: [6.0 * u, h + 4.0] }, map! {}, open, len);
            let knob = b.generator(3, "Handle", "ellipse", map! { color: color.as_str(), size: [64.0 * u, 64.0 * u] }, map! {}, open, len);
            let share = b.crop_share(right);
            for (t, v) in marks {
                let ease = Some(Ease::Bezier([0.65, 0.0, 0.35, 1.0]));
                if let Some(clip) = right {
                    // A picture that is wider than the frame is cut by its own width.
                    let v = 50.0 + (v - 50.0) * share;
                    b.run(Command::SetKey { clip, path: "transform.crop_left".into(), frame: t, value: v.into(), ease });
                }
                for clip in [line, knob].into_iter().flatten() {
                    b.run(Command::SetKey { clip, path: "transform.position".into(), frame: t, value: [(v / 100.0 - 0.5) * w, 0.0].into(), ease });
                }
            }
            let y = if b.vertical() { h * 0.24 } else { h * 0.36 };
            for (i, (name, side, from, until)) in [(&before, -1.0, 0.4, 6.8), (&after, 1.0, 2.0, 8.0)].into_iter().enumerate() {
                let t = crate::stage::text(name.as_str(), "Geist", 40.0).weight(700.0).within(w * 0.4, 1);
                let f = t.fit(u);
                let x = side * (w / 2.0 - w * 0.06 - f.w / 2.0 - 24.0 * u);
                let p = map! {
                    text: name.as_str(), font: "Geist", weight: 700.0, size: f.size, color: "#101113", box_color: color.as_str(),
                    box_padding: 18.0 * u, box_radius: 12.0 * u, shadow_color: "#00000000", anim_in: "fade", anim_out: "fade", anim_by: "all",
                    anim_in_time: b.f(0.4) as f64, anim_out_time: b.f(0.4) as f64,
                };
                let (a, z) = (b.f(from), b.f(until));
                b.generator(4 + i, "Label", "title", p, map! { position: [x, y] }, open + a, z - a);
            }
            b.sound_mark(open + b.f(0.9), "sound/whoosh-deep");
            let at = open + len;
            let len = b.f(5.0);
            let c = b.shot(0, if one { 0 } else { 1 }, at, len);
            b.motion(c, "slow-push-in");
            b.effect(c, "color", map! { exposure: -0.35 });
            b.title(1, "title-centred", at + b.f(0.6), len - b.f(0.8), &[("title", &ending), ("subtitle", "")]);
            b.out(c, 0.6);
            b.music(at + len);
        },
    ),
    t(
        "news-report",
        "News report",
        "Film",
        "broadcast headline ticker journalism television",
        24.0,
        &[
            ("headline", "Headline", "Storm closes the northern ferry route"),
            ("detail", "Detail", "Services expected to resume on Thursday"),
            ("place", "Place", "Bergen harbour"),
            ("ticker", "Ticker", "Ferries return on Thursday   |   Record crowd at the winter market   |   New tram line opens in May"),
            ("name", "Reporter", "Aiko Mori"),
            ("role", "Role", "Reporter"),
            ("color", "Colour", "#d3121f"),
        ],
        |b| {
            b.palette = ["#16324f", "#2a628f", "#d3121f", "#0a1420"];
            let (headline, detail, place, ticker, name, role, color) =
                (b.text("headline"), b.text("detail"), b.text("place"), b.text("ticker"), b.text("name"), b.text("role"), b.text("color"));
            let cuts = b.cuts(0, &[7.0, 5.0, 6.0, 6.0]);
            let mut last = None;
            for (i, w) in cuts.windows(2).enumerate() {
                let c = b.shot(0, i, w[0], w[1] - w[0]);
                b.motion(c, ["slow-push-in", "drift-left", "handheld", "slow-pull-out"][i]);
                b.cut(0, last, c, "clean-wipe");
                last = c;
            }
            b.title(1, "news-headline", b.f(0.5), cuts[1] - b.f(0.8), &[("headline", &headline), ("detail", &detail), ("color", &color)]);
            b.title(1, "live-location", cuts[1] + b.f(0.3), cuts[2] - cuts[1] - b.f(0.5), &[("place", &place), ("color", &color)]);
            b.title(1, "lower-third-card", cuts[2] + b.f(0.4), cuts[3] - cuts[2] - b.f(0.8), &[("name", &name), ("role", &role), ("color", &color)]);
            let (at, len) = (cuts[1], cuts[4] - cuts[1]);
            b.title(b.over(at, len), "news-ticker", at, len, &[("text", &ticker), ("color", &color)]);
            b.sound_mark(0, "sound/hit-trailer");
            b.music(cuts[4]);
        },
    ),
    t(
        "countdown-intro",
        "Countdown and drop",
        "Music",
        "start show stream party game energy opener",
        14.0,
        &[
            ("from", "Start number", "5"),
            ("words", "Words after it", "Here we go again"),
            ("title", "Title", "Saturday sessions"),
            ("color", "Colour", "#ff3d2e"),
            ("color2", "Second colour", "#f7f4ee"),
        ],
        |b| {
            b.palette = ["#ff3d2e", "#ff9f1c", "#3d0c11", "#0d0405"];
            let (from, words, title, color, color2) = (b.text("from"), b.text("words"), b.text("title"), b.text("color"), b.text("color2"));
            let n = from.trim().parse::<f64>().unwrap_or(5.0).clamp(1.0, 30.0).round();
            let count = b.f(n);
            let c = b.shot(0, 0, 0, count);
            b.motion(c, "push-in");
            b.effect(c, "color", map! { exposure: -0.6 });
            b.title(1, "countdown-ring", 0, count, &[("from", &from), ("color", &color)]);
            for i in 0..n as i64 {
                b.sound_mark(b.f(i as f64), "sound/tick");
            }
            let hit = b.f(3.0);
            b.title(0, "opener-stomp", count, hit, &[("text", &words), ("color", &color), ("color2", &color2)]);
            b.sound_mark(count, "sound/impact-cinematic");
            let (at, len) = (count + hit, b.f(5.0));
            let c = b.shot(0, 1, at, len);
            b.motion(c, "impact-shake");
            b.title(1, "title-bold", at, len, &[("title", &title), ("subtitle", ""), ("color", &color)]);
            b.out(c, 0.6);
            b.music(at + len);
        },
    ),
];

impl Build<'_> {
    /// Caption lines from the transcript of the voice, when it has one.
    fn captions(&mut self, len: i64) {
        let Some(t) = self.sounds.first().and_then(|m| m.transcript.clone()) else { return };
        let end = len as f64 / self.fps;
        let heard: Vec<_> = t.words.iter().filter(|w| w.end <= end).cloned().collect();
        let rules = vv_core::captions::LineRules { max_words: 5, ..Default::default() };
        let mut lines: Vec<CaptionLine> = vec![];
        for l in vv_core::captions::lines(&heard, &rules) {
            let start = self.f(l.start).max(lines.last().map_or(0, |p| p.start + p.duration));
            let stop = self.f(l.end).min(len);
            if stop <= start {
                continue;
            }
            let text = l.words.iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" ");
            let begin = start as f64 / self.fps;
            let words = l.words.into_iter().map(|w| vv_core::Word { start: (w.start - begin).max(0.0), end: (w.end - begin).max(0.0), ..w }).collect();
            lines.push(CaptionLine { start, duration: stop - start, text, words });
        }
        if lines.is_empty() {
            return;
        }
        let mut style = vv_core::captions::style(true);
        style.extend(map! { size: 54.0 * self.u, stroke: 0.0, place: [0.5, if self.vertical() { 0.78 } else { 0.84 }] });
        self.run(Command::SetCaptions { sequence: self.seq, track: None, name: None, lines, style });
    }

    /// How much of its own width a clip that fills the frame shows.
    fn crop_share(&self, clip: Option<Id>) -> f64 {
        let Some((_, _, c)) = clip.and_then(|c| self.ed.project().find_clip(c)) else { return 1.0 };
        let Content::Media { media } = c.content else { return 1.0 };
        let Some(m) = self.ed.project().media(media) else { return 1.0 };
        let (mw, mh) = (m.info.width.max(1) as f64, m.info.height.max(1) as f64);
        (self.w / self.h / (mw / mh)).min(1.0)
    }
}

fn find(id: &str) -> Option<&'static Template> {
    let id = id.strip_prefix("template/")?;
    TEMPLATES.iter().find(|t| t.id == id)
}

pub(crate) fn assets(out: &mut Vec<Asset>) {
    out.extend(TEMPLATES.iter().map(|t| Asset {
        id: format!("template/{}", t.id),
        kind: Kind::Template,
        name: t.name.into(),
        category: t.category.into(),
        tags: words(t.tags),
        seconds: Some(t.seconds),
        hit: 0.0,
        credit: crate::ours(),
    }));
}

pub(crate) fn fields(id: &str) -> Option<&'static [Field]> {
    find(id).map(|t| t.fields)
}

pub(crate) fn template(id: &str, p: &Project, media: &[Id], values: &[(String, String)]) -> Option<Vec<Command>> {
    let t = find(id)?;
    let get = |key: &str| value(t.fields, values, key);
    let mut settings: SequenceSettings = p.active().settings.clone();
    if t.id == "vertical-hook" && settings.width >= settings.height {
        let short = settings.width.min(settings.height);
        (settings.width, settings.height) = (short, (short as f64 * 16.0 / 9.0 / 2.0).round() as u32 * 2);
    }
    let items: Vec<MediaItem> = media.iter().filter_map(|id| p.media(*id)).map(|m| MediaItem::clone(m)).collect();
    let (sounds, pictures): (Vec<_>, Vec<_>) = items.into_iter().partition(|m| m.kind == MediaKind::Audio);
    let (w, h, fps) = (settings.width as f64, settings.height as f64, settings.rate.fps());
    let used = vec![0; pictures.len()];
    let mut b = Build {
        ed: Editor::new(p.clone()),
        cmds: vec![],
        seq: 0,
        w,
        h,
        u: w.min(h) / 1080.0,
        fps,
        pictures,
        sounds,
        get: &get,
        palette: ["#5b2be0", "#e0457b", "#0fb5c9", "#0b0b12"],
        used,
    };
    let title = [get("title"), get("headline"), get("name"), get("show")].into_iter().find(|s| !s.trim().is_empty());
    let name = title.map_or(t.name.to_string(), |s| format!("{}: {}", t.name, s.trim()));
    b.seq = b.run(Command::AddSequence { name, settings: Some(settings) })?.created.first().copied()?;
    b.run(Command::SetActiveSequence { id: b.seq })?;
    (t.build)(&mut b);
    Some(b.cmds)
}
