//! Motion presets: commands that animate the transform of one clip around where it rests now.

use crate::kit::words;
use crate::{Asset, Kind};
use vv_core::edit::ClipPatch;
use vv_core::model::Sequence;
use vv_core::{Command, Content, Ease, Id, Project, TrackKind, Value};

type P2 = [f64; 2];

struct Mover<'a> {
    clip: Id,
    len: i64,
    fps: f64,
    w: f64,
    h: f64,
    /// Counted from the lowest picture track, 0 to 1.
    depth: f64,
    bpm: f64,
    rest_pos: P2,
    rest_scale: P2,
    rest_turn: f64,
    rest_opacity: f64,
    clip_ref: &'a vv_core::Clip,
    out: Vec<Command>,
}

const SMOOTH: Ease = Ease::Bezier([0.45, 0.05, 0.55, 0.95]);
const GLIDE: Ease = Ease::Bezier([0.16, 1.0, 0.3, 1.0]);
const LEAVE: Ease = Ease::Bezier([0.7, 0.0, 0.84, 0.0]);

impl Mover<'_> {
    /// Frames of a time in seconds, at most this share of the clip.
    fn at(&self, seconds: f64, share: f64) -> i64 {
        ((seconds * self.fps).round() as i64).min((self.len as f64 * share) as i64).max(1)
    }
    fn end(&self) -> i64 {
        (self.len - 1).max(1)
    }
    /// Replaces what was on the parameter.
    fn keys<V: Into<Value> + Clone>(&mut self, path: &str, rest: V, list: &[(i64, V, Ease)]) {
        self.clear(path);
        self.out.push(Command::SetParam { clip: self.clip, path: path.into(), value: rest.into() });
        let mut last = -1;
        for (t, v, e) in list {
            // A very short clip puts keys on the same frame. The later one counts.
            let t = (*t).max(last);
            last = t;
            self.out.push(Command::SetKey { clip: self.clip, path: path.into(), frame: t, value: v.clone().into(), ease: Some(*e) });
        }
    }
    fn clear(&mut self, path: &str) {
        let key = path.trim_start_matches("transform.");
        if self.clip_ref.transform.get(key).is_some_and(|p| p.expr.is_some()) {
            self.out.push(Command::SetExpression { clip: self.clip, path: path.into(), expression: None });
        }
    }
    /// Scale as a factor of the resting size.
    fn scale(&mut self, list: &[(i64, f64, Ease)]) {
        let r = self.rest_scale;
        self.keys("transform.scale", r, &list.iter().map(|(t, k, e)| (*t, [r[0] * k, r[1] * k], *e)).collect::<Vec<_>>());
    }
    /// Position as an offset in shares of the frame.
    fn shift(&mut self, list: &[(i64, P2, Ease)]) {
        let (r, w, h) = (self.rest_pos, self.w, self.h);
        self.keys("transform.position", r, &list.iter().map(|(t, d, e)| (*t, [r[0] + d[0] * w, r[1] + d[1] * h], *e)).collect::<Vec<_>>());
    }
    /// Turn in degrees away from rest.
    fn turn(&mut self, list: &[(i64, f64, Ease)]) {
        let r = self.rest_turn;
        self.keys("transform.rotation", r, &list.iter().map(|(t, d, e)| (*t, r + d, *e)).collect::<Vec<_>>());
    }
    /// Opacity from 0 to 1 of the resting value.
    fn fade(&mut self, list: &[(i64, f64, Ease)]) {
        let r = self.rest_opacity;
        self.keys("transform.opacity", r, &list.iter().map(|(t, k, e)| (*t, r * k, *e)).collect::<Vec<_>>());
    }
    fn expr(&mut self, path: &str, text: String) {
        self.out.push(Command::SetExpression { clip: self.clip, path: path.into(), expression: Some(text) });
    }
    /// Expressions add to a fixed value, so keys from an earlier preset go away first.
    fn fixed<V: Into<Value>>(&mut self, path: &str, v: V) {
        self.out.push(Command::SetParam { clip: self.clip, path: path.into(), value: v.into() });
    }
    fn deep(&mut self) {
        self.out.push(Command::UpdateClips { ids: vec![self.clip], patch: Box::new(ClipPatch { three_d: Some(true), ..Default::default() }) });
    }
    fn motion_blur(&mut self) {
        self.out.push(Command::UpdateClips { ids: vec![self.clip], patch: Box::new(ClipPatch { motion_blur: Some(true), ..Default::default() }) });
    }
    /// A slow move that keeps a full-frame picture covering the frame: it only shifts as far as the enlargement allows.
    fn glide(&mut self, from: (f64, P2), to: (f64, P2), ease: Ease) {
        let end = self.end();
        let room = |(k, d): (f64, P2)| d.map(|v| v * (k - 1.0) / 2.0);
        self.scale(&[(0, from.0, ease), (end, to.0, Ease::Linear)]);
        self.shift(&[(0, room(from), ease), (end, room(to), Ease::Linear)]);
    }
    fn slide_in(&mut self, from: P2) {
        let t = self.at(0.7, 0.5);
        self.shift(&[(0, from, GLIDE), (t, [0.0; 2], Ease::Linear)]);
        self.motion_blur();
    }
    fn slide_out(&mut self, to: P2) {
        let (end, t) = (self.end(), self.at(0.55, 0.5));
        self.shift(&[((end - t).max(0), [0.0; 2], LEAVE), (end, to, Ease::Linear)]);
        self.motion_blur();
    }
}

struct Preset {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    tags: &'static str,
    run: fn(&mut Mover),
}

const fn m(id: &'static str, name: &'static str, category: &'static str, tags: &'static str, run: fn(&mut Mover)) -> Preset {
    Preset { id, name, category, tags, run }
}

static PRESETS: &[Preset] = &[
    m("slow-push-in", "Slow push in", "Camera", "zoom in gentle documentary", |m| m.glide((1.0, [0.0; 2]), (1.08, [0.0; 2]), Ease::Linear)),
    m("push-in", "Push in", "Camera", "zoom in drama closer", |m| m.glide((1.0, [0.0; 2]), (1.2, [0.0; 2]), SMOOTH)),
    m("snap-push-in", "Snap push in", "Camera", "zoom in fast comedy emphasis punch", |m| {
        let t = m.at(0.22, 0.4);
        m.scale(&[(0, 1.0, Ease::ExpoOut), (t, 1.32, Ease::Linear), (m.end(), 1.35, Ease::Linear)]);
        m.motion_blur();
    }),
    m("slow-pull-out", "Slow pull out", "Camera", "zoom out gentle reveal", |m| m.glide((1.1, [0.0; 2]), (1.0, [0.0; 2]), Ease::Linear)),
    m("pull-out", "Pull out", "Camera", "zoom out reveal wide", |m| m.glide((1.28, [0.0; 2]), (1.0, [0.0; 2]), SMOOTH)),
    m("ken-burns-left", "Ken Burns, to the left", "Camera", "photo pan zoom still", |m| m.glide((1.12, [-0.9, 0.0]), (1.18, [0.9, 0.0]), SMOOTH)),
    m("ken-burns-right", "Ken Burns, to the right", "Camera", "photo pan zoom still", |m| m.glide((1.12, [0.9, 0.0]), (1.18, [-0.9, 0.0]), SMOOTH)),
    m("ken-burns-up", "Ken Burns, upwards", "Camera", "photo pan zoom still tilt", |m| m.glide((1.14, [0.0, -0.9]), (1.18, [0.0, 0.9]), SMOOTH)),
    m("ken-burns-down", "Ken Burns, downwards", "Camera", "photo pan zoom still tilt", |m| m.glide((1.14, [0.0, 0.9]), (1.18, [0.0, -0.9]), SMOOTH)),
    m("ken-burns-in", "Ken Burns, into a corner", "Camera", "photo pan zoom still diagonal", |m| m.glide((1.02, [0.0, 0.0]), (1.26, [0.75, 0.65]), SMOOTH)),
    m("ken-burns-out", "Ken Burns, out of a corner", "Camera", "photo pan zoom still diagonal", |m| m.glide((1.26, [-0.75, 0.6]), (1.02, [0.0, 0.0]), SMOOTH)),
    m("drift-left", "Drift left", "Camera", "slow pan gentle", |m| m.glide((1.08, [-1.0, 0.0]), (1.08, [1.0, 0.0]), Ease::Linear)),
    m("drift-right", "Drift right", "Camera", "slow pan gentle", |m| m.glide((1.08, [1.0, 0.0]), (1.08, [-1.0, 0.0]), Ease::Linear)),
    m("drift-up", "Drift up", "Camera", "slow tilt gentle rise", |m| m.glide((1.08, [0.0, -1.0]), (1.08, [0.0, 1.0]), Ease::Linear)),
    m("parallax", "Parallax drift", "Camera", "depth layers move collage", |m| {
        // Higher tracks are nearer and move further. Use it on every layer of a stack.
        let d = 0.012 + 0.05 * m.depth;
        let end = m.end();
        let k = 1.0 + 2.2 * d;
        m.scale(&[(0, k, Ease::Linear), (end, k * (1.0 + d), Ease::Linear)]);
        m.shift(&[(0, [d, 0.0], SMOOTH), (end, [-d, 0.0], Ease::Linear)]);
    }),
    m("handheld", "Handheld", "Camera", "camera shake natural documentary organic", |m| {
        m.fixed("transform.position", m.rest_pos);
        m.fixed("transform.scale", m.rest_scale);
        m.fixed("transform.rotation", m.rest_turn);
        // A little larger, so that no edge shows.
        m.expr("transform.scale", "value * 1.03".into());
        m.expr(
            "transform.position",
            format!("value + noise(time * 0.7 + index * 31) * {:.1} + noise(time * 2.3 + index * 57 + 9) * {:.1}", m.h * 0.008, m.h * 0.0028),
        );
        m.expr("transform.rotation", "value + noise(time * 0.6 + 17) * 0.35 + noise(time * 1.9 + 71) * 0.1".into());
    }),
    m("handheld-strong", "Handheld, running", "Camera", "camera shake chase action war", |m| {
        m.fixed("transform.position", m.rest_pos);
        m.fixed("transform.scale", m.rest_scale);
        m.fixed("transform.rotation", m.rest_turn);
        m.expr("transform.scale", "value * 1.09".into());
        m.expr(
            "transform.position",
            format!("value + noise(time * 2.1 + index * 31) * {:.1} + noise(time * 6 + index * 57 + 9) * {:.1}", m.h * 0.018, m.h * 0.009),
        );
        m.expr("transform.rotation", "value + noise(time * 1.7 + 17) * 0.9 + noise(time * 5 + 71) * 0.35".into());
        m.motion_blur();
    }),
    m("dutch-roll", "Slow roll", "Camera", "rotate tilt unease dutch angle", |m| {
        let end = m.end();
        m.scale(&[(0, 1.12, Ease::Linear), (end, 1.16, Ease::Linear)]);
        m.turn(&[(0, -2.0, SMOOTH), (end, 2.6, Ease::Linear)]);
    }),
    m("fade-in", "Fade in", "In", "appear soft opacity", |m| {
        let t = m.at(0.6, 0.5);
        m.fade(&[(0, 0.0, Ease::EaseOut), (t, 1.0, Ease::Linear)]);
    }),
    m("rise-in", "Rise in", "In", "appear up soft", |m| {
        let t = m.at(0.7, 0.5);
        m.shift(&[(0, [0.0, 0.06], GLIDE), (t, [0.0; 2], Ease::Linear)]);
        let f = m.at(0.4, 0.4);
        m.fade(&[(0, 0.0, Ease::EaseOut), (f, 1.0, Ease::Linear)]);
    }),
    m("pop-in", "Pop in", "In", "scale overshoot playful sticker", |m| {
        let t = m.at(0.4, 0.5);
        m.scale(&[(0, 0.0, Ease::Bezier([0.34, 1.56, 0.64, 1.0])), (t, 1.0, Ease::Linear)]);
    }),
    m("bounce-in", "Bounce in", "In", "scale elastic playful fun", |m| {
        let t = m.at(0.9, 0.6);
        m.scale(&[(0, 0.0, Ease::ElasticOut), (t, 1.0, Ease::Linear)]);
    }),
    m("drop-in", "Drop in", "In", "fall gravity bounce floor", |m| {
        let t = m.at(0.9, 0.6);
        m.shift(&[(0, [0.0, -1.1], Ease::BounceOut), (t, [0.0; 2], Ease::Linear)]);
    }),
    m("slide-in-left", "Slide in from the left", "In", "enter move", |m| m.slide_in([-1.1, 0.0])),
    m("slide-in-right", "Slide in from the right", "In", "enter move", |m| m.slide_in([1.1, 0.0])),
    m("slide-in-up", "Slide in from below", "In", "enter move up", |m| m.slide_in([0.0, 1.1])),
    m("slide-in-down", "Slide in from above", "In", "enter move down", |m| m.slide_in([0.0, -1.1])),
    m("whip-in", "Whip in", "In", "enter fast blur energy", |m| {
        let (t, s) = (m.at(0.2, 0.4), m.at(0.42, 0.6));
        m.shift(&[(0, [1.3, 0.0], Ease::ExpoOut), (t, [-0.025, 0.0], Ease::EaseInOut), (s, [0.0; 2], Ease::Linear)]);
        m.motion_blur();
    }),
    m("spin-in", "Spin in", "In", "rotate scale enter", |m| {
        let t = m.at(0.7, 0.5);
        m.scale(&[(0, 0.0, GLIDE), (t, 1.0, Ease::Linear)]);
        m.turn(&[(0, -270.0, GLIDE), (t, 0.0, Ease::Linear)]);
        m.motion_blur();
    }),
    m("swing-in", "Swing in", "In", "rotate pendulum settle sign", |m| {
        let t = [0.0, 0.28, 0.55, 0.82, 1.1].map(|s| if s == 0.0 { 0 } else { m.at(s, 0.6 * s / 1.1) });
        m.turn(&[(t[0], -24.0, Ease::EaseOut), (t[1], 10.0, SMOOTH), (t[2], -5.0, SMOOTH), (t[3], 2.0, SMOOTH), (t[4], 0.0, Ease::Linear)]);
        let f = m.at(0.2, 0.3);
        m.fade(&[(0, 0.0, Ease::Linear), (f, 1.0, Ease::Linear)]);
    }),
    m("zoom-settle", "Settle from large", "In", "scale land logo stomp impact", |m| {
        let t = m.at(0.45, 0.5);
        m.scale(&[(0, 2.2, Ease::ExpoOut), (t, 1.0, Ease::Linear)]);
        let f = m.at(0.15, 0.3);
        m.fade(&[(0, 0.0, Ease::Linear), (f, 1.0, Ease::Linear)]);
        m.motion_blur();
    }),
    m("flip-in", "Flip in", "In", "3d card turn enter", |m| {
        let t = m.at(0.75, 0.5);
        m.deep();
        m.keys("transform.rotation_y", 0.0, &[(0, -92.0, Ease::Bezier([0.2, 1.3, 0.4, 1.0])), (t, 0.0, Ease::Linear)]);
    }),
    m("fade-out", "Fade out", "Out", "leave soft opacity", |m| {
        let (end, t) = (m.end(), m.at(0.6, 0.5));
        m.fade(&[((end - t).max(0), 1.0, Ease::EaseIn), (end, 0.0, Ease::Linear)]);
    }),
    m("pop-out", "Pop out", "Out", "scale leave playful", |m| {
        let (end, t) = (m.end(), m.at(0.35, 0.5));
        m.scale(&[((end - t).max(0), 1.0, Ease::Bezier([0.36, 0.0, 0.66, -0.56])), (end, 0.0, Ease::Linear)]);
    }),
    m("slide-out-left", "Slide out to the left", "Out", "leave move exit", |m| m.slide_out([-1.1, 0.0])),
    m("slide-out-right", "Slide out to the right", "Out", "leave move exit", |m| m.slide_out([1.1, 0.0])),
    m("slide-out-up", "Slide out upwards", "Out", "leave move exit", |m| m.slide_out([0.0, -1.1])),
    m("slide-out-down", "Slide out downwards", "Out", "leave move exit", |m| m.slide_out([0.0, 1.1])),
    m("spin-out", "Spin out", "Out", "rotate scale leave", |m| {
        let (end, t) = (m.end(), m.at(0.6, 0.5));
        let s = (end - t).max(0);
        m.scale(&[(s, 1.0, LEAVE), (end, 0.0, Ease::Linear)]);
        m.turn(&[(s, 0.0, LEAVE), (end, 200.0, Ease::Linear)]);
        m.motion_blur();
    }),
    m("shake", "Shake", "Loop", "vibrate nervous earthquake", |m| {
        m.fixed("transform.position", m.rest_pos);
        m.expr("transform.position", format!("value + noise(time * 14 + index * 31) * {:.1}", m.h * 0.012));
    }),
    m("impact-shake", "Impact shake", "Loop", "hit explosion boom decay", |m| {
        let r = m.rest_scale;
        m.fixed("transform.position", m.rest_pos);
        m.fixed("transform.scale", r);
        m.fixed("transform.rotation", m.rest_turn);
        m.expr("transform.position", format!("value + noise(time * 18 + index * 31) * {:.1} * exp(0 - time * 4.5)", m.h * 0.05));
        m.expr("transform.rotation", "value + noise(time * 15 + 71) * 2.2 * exp(0 - time * 4.5)".into());
        m.expr("transform.scale", "value * (1 + 0.07 * exp(0 - time * 4.5))".into());
        m.motion_blur();
    }),
    m("pulse-to-beat", "Pulse to the beat", "Loop", "music scale bounce rhythm", |m| {
        m.fixed("transform.scale", m.rest_scale);
        m.expr("transform.scale", format!("value * (1 + 0.07 * beat({:.2}))", m.bpm));
    }),
    m("float", "Float", "Loop", "hover gentle weightless logo", |m| {
        m.fixed("transform.position", m.rest_pos);
        m.fixed("transform.rotation", m.rest_turn);
        m.expr("transform.position", format!("value + (index == 1 ? sin(time * 1.5) * {:.1} : sin(time * 0.9) * {:.1})", m.h * 0.014, m.h * 0.006));
        m.expr("transform.rotation", "value + sin(time * 1.1 + 0.6) * 0.9".into());
    }),
    m("wobble", "Wobble", "Loop", "rotate jelly funny sticker", |m| {
        m.fixed("transform.rotation", m.rest_turn);
        m.expr("transform.rotation", "value + sin(time * 9) * 4".into());
    }),
    m("pendulum", "Pendulum", "Loop", "swing hang clock", |m| {
        m.fixed("transform.rotation", m.rest_turn);
        m.expr("transform.rotation", "value + sin(time * 2.6) * 9".into());
    }),
    m("spin", "Keep spinning", "Loop", "rotate turn record wheel", |m| {
        m.fixed("transform.rotation", m.rest_turn);
        m.expr("transform.rotation", "value + time * 60".into());
    }),
    m("flicker", "Flicker", "Loop", "opacity light neon broken horror", |m| {
        m.fixed("transform.opacity", m.rest_opacity);
        m.expr("transform.opacity", "value * (noise(time * 9) > 0.35 ? 0.45 : 0.92 + 0.08 * noise(time * 23))".into());
    }),
    m("turn-3d", "3D turn", "3D", "perspective rotate slow product", |m| {
        let end = m.end();
        m.deep();
        m.keys("transform.rotation_y", 0.0, &[(0, -24.0, SMOOTH), (end, 24.0, Ease::Linear)]);
    }),
    m("lean-back", "3D lean back", "3D", "perspective tilt opening crawl", |m| {
        let end = m.end();
        m.deep();
        m.keys("transform.rotation_x", 0.0, &[(0, 0.0, SMOOTH), (end, 28.0, Ease::Linear)]);
    }),
    m("full-turn-3d", "3D full turn", "3D", "perspective rotate coin loop logo", |m| {
        let t = m.at(1.4, 0.9);
        m.deep();
        m.keys("transform.rotation_y", 0.0, &[(0, 0.0, SMOOTH), (t, 360.0, Ease::Linear)]);
        m.motion_blur();
    }),
    m("fly-in-3d", "3D fly in", "3D", "perspective depth far enter", |m| {
        let t = m.at(0.9, 0.6);
        m.deep();
        m.keys("transform.z", 0.0, &[(0, 6000.0, GLIDE), (t, 0.0, Ease::Linear)]);
        m.keys("transform.rotation_x", 0.0, &[(0, 50.0, GLIDE), (t, 0.0, Ease::Linear)]);
        let f = m.at(0.3, 0.3);
        m.fade(&[(0, 0.0, Ease::EaseOut), (f, 1.0, Ease::Linear)]);
    }),
];

pub(crate) fn assets(out: &mut Vec<Asset>) {
    out.extend(PRESETS.iter().map(|m| Asset {
        id: format!("motion/{}", m.id),
        kind: Kind::Motion,
        name: m.name.into(),
        category: m.category.into(),
        tags: words(m.tags),
        seconds: None,
        hit: 0.0,
        credit: crate::ours(),
    }));
}

/// Tempo of the first music in the sequence that has been analysed.
fn tempo(p: &Project, s: &Sequence) -> f64 {
    let found = s.tracks_of(TrackKind::Audio).flat_map(|t| &t.clips).find_map(|c| match c.content {
        Content::Media { media } => p.media(media)?.analysis.as_ref()?.bpm,
        _ => None,
    });
    found.filter(|b| (20.0..=300.0).contains(b)).unwrap_or(120.0)
}

pub(crate) fn motion(id: &str, p: &Project, clip: Id) -> Option<Vec<Command>> {
    let preset = PRESETS.iter().find(|m| Some(m.id) == id.strip_prefix("motion/"))?;
    let (s, _, c) = p.find_clip(clip)?;
    let at = s.tracks_of(TrackKind::Video).position(|t| t.clips.iter().any(|x| x.id == clip)).unwrap_or(0);
    let tracks = s.tracks_of(TrackKind::Video).filter(|t| !t.clips.is_empty()).count().max(2) - 1;
    // The value itself stays at rest while keys move it, so a preset can be applied again or swapped.
    let rest = |key: &str, d: Vec<f64>| c.transform.get(key).map_or(d, |p| p.value.list());
    let pair = |v: Vec<f64>| [v.first().copied().unwrap_or(0.0), v.get(1).or(v.first()).copied().unwrap_or(0.0)];
    let one = |v: Vec<f64>| v.first().copied().unwrap_or(0.0);
    let mut m = Mover {
        clip,
        len: c.duration,
        fps: s.settings.rate.fps(),
        w: s.settings.width as f64,
        h: s.settings.height as f64,
        depth: (at as f64 / tracks as f64).min(1.0),
        bpm: tempo(p, s),
        rest_pos: pair(rest("position", vec![0.0, 0.0])),
        rest_scale: pair(rest("scale", vec![100.0, 100.0])),
        rest_turn: one(rest("rotation", vec![0.0])),
        rest_opacity: one(rest("opacity", vec![100.0])),
        clip_ref: c,
        out: vec![],
    };
    (preset.run)(&mut m);
    Some(m.out)
}
