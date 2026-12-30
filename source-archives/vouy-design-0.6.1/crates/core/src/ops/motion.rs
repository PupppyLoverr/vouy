//! Animations: keyframes, clips from presets, and the timeline of a page.

use vds_doc::motion::edit::{self, KeyRef};
use vds_doc::motion::{
    AnimProperty, AnimValue, Clip, ClipRepeat, Ease, Keyframe, NodeMotion, PRESETS, Preset, TimelineSettings, animated_nodes, base_position, find_preset,
    keyframed_value_at,
};
use vds_doc::{Command, DocError, Document, NodeId, Vec2};
use vds_engine::edit::{Edit, Tx};

use super::{check_layers, in_instance, top_level};
use crate::editor::{EditError, EditResult, Editor};

pub const MAX_CLIPS: usize = 100;
pub const MAX_KEYS: usize = 5000;
pub const MAX_TIME: u32 = TimelineSettings::MAX_DURATION_MS;
const MAX_REPEAT: u32 = 10_000;
const MAX_VALUE: f32 = 1e6;

/// A key or a clip that a layer moves with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Beat {
    Key(KeyRef),
    Clip(NodeId, u32),
}

impl Beat {
    pub fn node(&self) -> NodeId {
        match self {
            Beat::Key(k) => k.node,
            Beat::Clip(id, _) => *id,
        }
    }
}

/// Puts the animation of a layer from a file into the range that can be played.
pub(crate) fn mend(m: &mut NodeMotion) {
    let near = |v: f32| if v.is_finite() { v.clamp(-MAX_VALUE, MAX_VALUE) } else { 0. };
    let near2 = |v: Vec2| Vec2::new(near(v.x), near(v.y));
    for t in &mut m.tracks {
        t.keys.truncate(MAX_KEYS);
        for k in &mut t.keys {
            k.time_ms = k.time_ms.min(MAX_TIME);
            k.easing = tame(k.easing);
            k.value = match k.value {
                AnimValue::Scalar(v) => AnimValue::Scalar(near(v)),
                AnimValue::Vec2(v) => AnimValue::Vec2(near2(v)),
                c => c,
            };
        }
    }
    m.clips.truncate(MAX_CLIPS);
    m.clips.iter_mut().for_each(tame_clip);
}

fn tame(e: Ease) -> Ease {
    match e.sanitized() {
        Ease::CustomBezier([a, b, c, d]) => Ease::CustomBezier([a, b.clamp(-10., 10.), c, d.clamp(-10., 10.)]),
        e => e,
    }
}

fn tame_clip(c: &mut Clip) {
    c.sanitize();
    c.easing = tame(c.easing);
    c.amount = c.amount.clamp(-MAX_VALUE, MAX_VALUE);
    for v in [&mut c.from, &mut c.to] {
        *v = Vec2::new(v.x.clamp(-MAX_VALUE, MAX_VALUE), v.y.clamp(-MAX_VALUE, MAX_VALUE));
    }
    c.delay_ms = c.delay_ms.min(MAX_TIME);
    c.duration_ms = c.duration_ms.clamp(1, MAX_TIME);
    if let ClipRepeat::Times(n) = &mut c.repeat {
        *n = (*n).clamp(1, MAX_REPEAT);
    }
}

/// The motion of each layer that a command changes.
fn motions(cmd: Command, out: &mut Vec<(NodeId, NodeMotion)>) {
    match cmd {
        Command::SetNodeMotion { node, motion } => out.push((node, *motion)),
        Command::Batch(all) => all.into_iter().for_each(|c| motions(c, out)),
        _ => {}
    }
}

fn check_time(ms: u32) -> EditResult {
    if ms <= MAX_TIME { Ok(()) } else { Err(EditError::invalid("An animation can be ten minutes long.")) }
}

fn check_value(v: &AnimValue) -> EditResult {
    let fits = match v {
        AnimValue::Scalar(v) => v.abs() <= MAX_VALUE,
        AnimValue::Vec2(v) => v.x.abs() <= MAX_VALUE && v.y.abs() <= MAX_VALUE,
        AnimValue::Color(c) => [c.r, c.g, c.b, c.a].iter().all(|v| (0. ..=1.).contains(v)),
    };
    if v.is_finite() && fits { Ok(()) } else { Err(EditError::invalid("This value is out of range.")) }
}

fn check_motion(m: &NodeMotion) -> EditResult {
    if m.clips.len() > MAX_CLIPS || m.tracks.iter().any(|t| t.keys.len() > MAX_KEYS) {
        return Err(EditError::invalid("This layer has too many animations."));
    }
    m.tracks.iter().flat_map(|t| &t.keys).map(|k| k.time_ms).chain(m.clips.iter().map(|c| c.delay_ms)).try_for_each(check_time)
}

/// The last moment something changes. What repeats forever counts one round.
pub fn end_of(m: &NodeMotion) -> u32 {
    let keys = m.tracks.iter().filter_map(|t| t.end_ms());
    let clips = m.clips.iter().map(|c| c.delay_ms.saturating_add(c.total_ms().unwrap_or(c.duration_ms)));
    keys.chain(clips).max().unwrap_or(0)
}

/// The first moment something changes.
pub fn start_of(m: &NodeMotion) -> Option<u32> {
    m.tracks.iter().filter_map(|t| t.start_ms()).chain(m.clips.iter().map(|c| c.delay_ms)).min()
}

impl Editor {
    /// Timeline of the current page.
    pub fn timeline(&self) -> TimelineSettings {
        self.doc.timeline(self.page())
    }

    /// Length, speed and repetition of the timeline of the current page.
    pub fn set_timeline(&mut self, length_ms: u32, fps: u32, looping: bool) -> EditResult<bool> {
        if !(10..=MAX_TIME).contains(&length_ms) {
            return Err(EditError::invalid("A timeline is from 10 milliseconds to ten minutes long."));
        }
        if !(1..=TimelineSettings::MAX_FPS).contains(&fps) {
            return Err(EditError::invalid("Choose between 1 and 240 pictures a second."));
        }
        let settings = TimelineSettings { duration_ms: length_ms, fps, looping };
        if settings == self.timeline() {
            return Ok(false);
        }
        self.exec(Command::SetTimeline { page: self.page(), settings })
    }

    /// The layers of the current page that are animated, back to front.
    pub fn animated(&self) -> Vec<NodeId> {
        animated_nodes(&self.doc, self.page())
    }

    /// Changes the motion of layers, live or as one undo step. `f` works from the state before a live change.
    fn animate<T: Default>(&mut self, ids: &[NodeId], live: bool, f: impl FnOnce(&Document) -> EditResult<(Command, T)>) -> EditResult<T> {
        check_layers(&self.doc, ids)?;
        if ids.iter().any(|id| self.is_locked(*id)) {
            return Err(EditError::invalid("This layer is locked."));
        }
        if ids.iter().any(|id| in_instance(&self.doc, *id)) {
            return Err(EditError::invalid("Animate the instance itself, or the layers of its main component."));
        }
        let pose = self.suspend_pose();
        let mut out = Ok(T::default());
        let run = |doc: &mut Document, ed: &mut Edit| match f(doc) {
            Ok((cmd, value)) => {
                let mut all = Vec::new();
                motions(cmd, &mut all);
                out = all.iter().try_for_each(|(_, m)| check_motion(m)).map(|()| value);
                if out.is_ok() {
                    for (id, mut motion) in all {
                        motion.normalize();
                        if let Some(n) = ed.node(doc, id) {
                            n.motion = motion.into();
                        }
                    }
                }
            }
            Err(EditError::Doc(DocError::InvalidMotion("nothing to change"))) => {}
            Err(e) => out = Err(e),
        };
        if live {
            self.preview(run);
        } else {
            self.cancel_live();
            let done = self.transact(|doc, tx: &mut Tx| {
                run(doc, &mut tx.ed);
                Ok(())
            });
            if let Err(e) = done {
                out = Err(e);
            }
        }
        self.resume_pose(pose);
        out
    }

    /// Makes the timeline of the page long enough for what `ids` do.
    pub fn fit_timeline_to(&mut self, ids: &[NodeId]) -> EditResult {
        let end = ids.iter().filter_map(|id| self.doc.get(*id)).map(|n| end_of(&n.motion)).max().unwrap_or(0).min(MAX_TIME);
        let t = self.timeline();
        if end > t.duration_ms {
            self.set_timeline(end, t.fps, t.looping)?;
        }
        Ok(())
    }

    /// Sets a keyframe. Without a value it holds what the layer looks like at that moment.
    pub fn set_key(&mut self, id: NodeId, property: AnimProperty, time_ms: u32, value: Option<AnimValue>, easing: Option<Ease>) -> EditResult {
        check_time(time_ms)?;
        value.iter().try_for_each(check_value)?;
        if keyframed_value_at(self.node(id)?, property, time_ms as f32).is_none() {
            return Err(EditError::invalid(format!("This layer has no {} that could change.", property.name().to_lowercase())));
        }
        self.one_step(|e| {
            e.animate(&[id], false, |doc| Ok((edit::add_keyframe(doc, id, property, time_ms, value, easing.map(tame))?, ())))?;
            e.fit_timeline_to(&[id])
        })
    }

    /// Sets the value of keys that exist.
    pub fn set_key_value(&mut self, key: KeyRef, value: AnimValue, live: bool) -> EditResult {
        check_value(&value)?;
        self.animate(&[key.node], live, |doc| Ok((edit::set_keyframe_value(doc, key, value)?, ())))
    }

    /// How the change that starts at a key, or a clip, goes over time.
    pub fn set_easing(&mut self, beats: &[Beat], easing: Ease, live: bool) -> EditResult {
        let ids = nodes_of(beats);
        self.animate(&ids, live, |doc| {
            each_motion(doc, &ids, |id, m| {
                let has = |b: Beat| beats.contains(&b);
                for t in &mut m.tracks {
                    let property = t.property;
                    t.keys.iter_mut().filter(|k| has(Beat::Key(KeyRef::new(id, property, k.time_ms)))).for_each(|k| k.easing = tame(easing));
                }
                m.clips.iter_mut().filter(|c| has(Beat::Clip(id, c.id))).for_each(|c| c.easing = tame(easing));
            })
        })
    }

    /// Moves keys and clips in time, all by the same amount and none before the start. Returns where they are then.
    pub fn move_beats(&mut self, beats: &[Beat], by_ms: i64, live: bool) -> EditResult<Vec<Beat>> {
        let ids = nodes_of(beats);
        self.animate(&ids, live, |doc| {
            let first = beats.iter().filter_map(|b| time_of(doc, *b)).min().unwrap_or(0);
            let by = by_ms.max(-i64::from(first));
            let to = |t: u32| (i64::from(t) + by).clamp(0, i64::from(MAX_TIME)) as u32;
            retime(doc, &ids, beats, to, 1.)
        })
    }

    /// Spreads or tightens keys and clips around a moment.
    pub fn stretch_beats(&mut self, beats: &[Beat], pivot_ms: u32, factor: f32, live: bool) -> EditResult<Vec<Beat>> {
        if !(0.01..=100.).contains(&factor) {
            return Err(EditError::invalid("Stretch by a factor from 0.01 to 100."));
        }
        let ids = nodes_of(beats);
        let to = |t: u32| (pivot_ms as f32 + (t as f32 - pivot_ms as f32) * factor).round().clamp(0., MAX_TIME as f32) as u32;
        self.animate(&ids, live, |doc| retime(doc, &ids, beats, to, factor))
    }

    pub fn remove_beats(&mut self, beats: &[Beat]) -> EditResult {
        let ids = nodes_of(beats);
        self.animate(&ids, false, |doc| {
            each_motion(doc, &ids, |id, m| {
                for t in &mut m.tracks {
                    let property = t.property;
                    t.keys.retain(|k| !beats.contains(&Beat::Key(KeyRef::new(id, property, k.time_ms))));
                }
                m.clips.retain(|c| !beats.contains(&Beat::Clip(id, c.id)));
            })
        })
    }

    /// Starts a preset of the library on layers. The timeline grows when it is too short.
    pub fn add_preset(&mut self, ids: &[NodeId], name: &str, at_ms: u32) -> EditResult<Vec<Beat>> {
        let preset = preset(name)?;
        check_time(at_ms)?;
        let mut made = Vec::new();
        self.one_step(|e| {
            made = e.animate(ids, false, |doc| {
                let first = |id: &NodeId| doc.get(*id).map_or(0, |n| n.motion.next_clip_id());
                let count = preset.clips().len() as u32;
                let made = ids.iter().flat_map(|id| (first(id)..first(id) + count).map(|c| Beat::Clip(*id, c))).collect::<Vec<_>>();
                Ok((edit::apply_preset(doc, ids, preset, at_ms)?, made))
            })?;
            e.fit_timeline_to(ids)
        })?;
        Ok(made)
    }

    /// The same for a preset that repeats, which plays once and is still again.
    pub fn add_preset_once(&mut self, ids: &[NodeId], name: &str, at_ms: u32) -> EditResult<Vec<Beat>> {
        self.one_step(|e| {
            let made = e.add_preset(ids, name, at_ms)?;
            // There and back are two rounds.
            e.change_clips(&made, false, |c| {
                if c.repeat == ClipRepeat::Infinite {
                    c.repeat = if c.yoyo { ClipRepeat::Times(2) } else { ClipRepeat::Once };
                }
            })?;
            e.fit_timeline_to(ids)?;
            Ok(made)
        })
    }

    /// Changes one clip of a layer.
    pub fn change_clip(&mut self, id: NodeId, clip: u32, live: bool, f: impl FnOnce(&mut Clip)) -> EditResult {
        self.animate(&[id], live, |doc| {
            let mut c = doc.get(id).and_then(|n| n.motion.clip(clip)).cloned().ok_or_else(|| EditError::invalid("This animation is gone."))?;
            f(&mut c);
            c.id = clip;
            tame_clip(&mut c);
            Ok((edit::update_clip(doc, id, c)?, ()))
        })
    }

    /// Changes every clip in `beats`.
    pub fn change_clips(&mut self, beats: &[Beat], live: bool, f: impl Fn(&mut Clip)) -> EditResult {
        let ids = nodes_of(beats);
        self.animate(&ids, live, |doc| {
            each_motion(doc, &ids, |id, m| {
                for c in m.clips.iter_mut().filter(|c| beats.contains(&Beat::Clip(id, c.id))) {
                    let own = c.id;
                    f(c);
                    c.id = own;
                    tame_clip(c);
                }
            })
        })
    }

    /// Sets the same property of several layers at one moment. `value` gets what each of them shows then.
    pub fn set_keys(&mut self, ids: &[NodeId], property: AnimProperty, time_ms: u32, live: bool, value: impl Fn(AnimValue) -> AnimValue) -> EditResult {
        check_time(time_ms)?;
        self.animate(ids, live, |doc| {
            for v in ids.iter().filter_map(|id| keyframed_value_at(doc.get(*id)?, property, time_ms as f32)) {
                check_value(&value(v))?;
            }
            each_motion(doc, ids, |id, m| {
                let Some(now) = doc.get(id).and_then(|n| keyframed_value_at(n, property, time_ms as f32)) else { return };
                m.ensure_track(property).set_key(time_ms, value(now), None);
            })
        })
    }

    /// Hides the keys of a property without losing them, or shows them again.
    pub fn show_track(&mut self, id: NodeId, property: AnimProperty, visible: bool) -> EditResult {
        self.animate(&[id], false, |doc| Ok((edit::set_track_visible(doc, id, property, visible)?, ())))
    }

    pub fn show_clip(&mut self, id: NodeId, clip: u32, visible: bool) -> EditResult {
        self.change_clip(id, clip, false, |c| c.visible = visible)
    }

    pub fn remove_track(&mut self, id: NodeId, property: AnimProperty) -> EditResult {
        self.animate(&[id], false, |doc| Ok((edit::remove_track(doc, id, property)?, ())))
    }

    /// Lets layers start one after the other, in the order given, `step_ms` apart.
    pub fn stagger(&mut self, ids: &[NodeId], step_ms: u32) -> EditResult {
        let moving: Vec<NodeId> = ids.iter().copied().filter(|id| self.doc.get(*id).is_some_and(|n| !n.motion.is_empty())).collect();
        if moving.len() < 2 {
            return Err(EditError::invalid("Choose two or more animated layers."));
        }
        check_time(step_ms.saturating_mul(moving.len() as u32))?;
        self.one_step(|e| {
            e.animate(&moving, false, |doc| {
                let start = |id: &NodeId| doc.get(*id).and_then(|n| start_of(&n.motion)).unwrap_or(0);
                let first = moving.iter().map(start).min().unwrap_or(0);
                let mut at = moving.iter().enumerate().map(|(i, id)| (*id, i64::from(first) + i as i64 * i64::from(step_ms) - i64::from(start(id))));
                each_motion(doc, &moving, |_, m| shift(m, at.next().map_or(0, |a| a.1)))
            })?;
            e.fit_timeline_to(&moving)
        })
    }

    /// Layers from top to bottom and left to right, as they are read.
    pub fn reading_order(&self, ids: &[NodeId]) -> Vec<NodeId> {
        let mut all: Vec<(NodeId, f32, f32)> = ids.iter().filter_map(|id| self.bounds(*id).map(|b| (*id, b.y + b.h / 2., b.x))).collect();
        all.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)));
        let slack = ids.iter().filter_map(|id| self.bounds(*id)).map(|b| b.h).fold(f32::MAX, f32::min) / 2.;
        let mut rows: Vec<Vec<(NodeId, f32, f32)>> = Vec::new();
        for l in all {
            match rows.last_mut().filter(|r| (r[0].1 - l.1).abs() <= slack) {
                Some(r) => r.push(l),
                None => rows.push(vec![l]),
            }
        }
        rows.iter_mut().for_each(|r| r.sort_by(|a, b| a.2.total_cmp(&b.2)));
        rows.into_iter().flatten().map(|l| l.0).collect()
    }

    /// Gives layers the animation of another one, in place of their own. A path starts where each layer is.
    pub fn paste_motion(&mut self, ids: &[NodeId], motion: &NodeMotion, from: Vec2) -> EditResult {
        let mut motion = motion.clone();
        mend(&mut motion);
        if motion.is_empty() {
            return Err(EditError::invalid("There is no animation to paste."));
        }
        let ids = top_level(&self.doc, ids)?;
        self.one_step(|e| {
            e.animate(&ids, false, |doc| {
                each_motion(doc, &ids, |id, m| {
                    *m = motion.clone();
                    let Some(n) = doc.get(id) else { return };
                    let at = base_position(n);
                    m.tracks.retain(|t| vds_doc::motion::base_value(n, t.property).is_some());
                    m.move_path(Vec2::new(at.x - from.x, at.y - from.y));
                })
            })?;
            e.fit_timeline_to(&ids)
        })
    }

    pub fn clear_motion(&mut self, ids: &[NodeId]) -> EditResult {
        self.animate(ids, false, |doc| each_motion(doc, ids, |_, m| *m = NodeMotion::default()))
    }
}

pub fn preset(name: &str) -> EditResult<&'static Preset> {
    find_preset(name).ok_or_else(|| {
        let all: Vec<&str> = PRESETS.iter().map(|p| p.name).collect();
        EditError::invalid(format!("There is no preset \"{name}\". Choose one of: {}.", all.join(", ")))
    })
}

fn nodes_of(beats: &[Beat]) -> Vec<NodeId> {
    let mut ids: Vec<NodeId> = beats.iter().map(Beat::node).collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// When a key is, or when a clip starts.
pub fn time_of(doc: &Document, beat: Beat) -> Option<u32> {
    let m = &doc.get(beat.node())?.motion;
    match beat {
        Beat::Key(k) => m.track(k.property)?.key_at(k.time_ms).map(|k| k.time_ms),
        Beat::Clip(_, id) => m.clip(id).map(|c| c.delay_ms),
    }
}

/// Runs `f` on a copy of each motion and returns the command that puts them in place.
fn each_motion(doc: &Document, ids: &[NodeId], mut f: impl FnMut(NodeId, &mut NodeMotion)) -> EditResult<(Command, ())> {
    let mut all = Vec::new();
    for id in ids {
        let mut motion = doc.get(*id).ok_or(EditError::NoLayer(id.0))?.motion.clone();
        f(*id, &mut motion);
        all.push(Command::SetNodeMotion { node: *id, motion: Box::new(motion.into_inner()) });
    }
    Ok((Command::Batch(all), ()))
}

fn shift(m: &mut NodeMotion, by: i64) {
    let to = |t: u32| (i64::from(t) + by).clamp(0, i64::from(MAX_TIME)) as u32;
    m.tracks.iter_mut().flat_map(|t| &mut t.keys).for_each(|k| k.time_ms = to(k.time_ms));
    m.clips.iter_mut().for_each(|c| c.delay_ms = to(c.delay_ms));
}

/// Moves the places that keys hold.
pub(super) fn move_path(m: &mut NodeMotion, by: Vec2) {
    m.move_path(by);
}

fn retime(doc: &Document, ids: &[NodeId], beats: &[Beat], to: impl Fn(u32) -> u32, longer: f32) -> EditResult<(Command, Vec<Beat>)> {
    let mut moved = Vec::new();
    let (cmd, ()) = each_motion(doc, ids, |id, m| {
        for t in &mut m.tracks {
            let property = t.property;
            let (mut taken, kept): (Vec<Keyframe>, Vec<Keyframe>) =
                t.keys.iter().copied().partition(|k| beats.contains(&Beat::Key(KeyRef::new(id, property, k.time_ms))));
            for k in &mut taken {
                k.time_ms = to(k.time_ms);
                moved.push(Beat::Key(KeyRef::new(id, property, k.time_ms)));
            }
            // A key that lands on another one replaces it.
            t.keys = kept.into_iter().chain(taken).collect();
        }
        for c in m.clips.iter_mut().filter(|c| beats.contains(&Beat::Clip(id, c.id))) {
            c.delay_ms = to(c.delay_ms);
            c.duration_ms = ((c.duration_ms as f32 * longer).round() as u32).clamp(1, MAX_TIME);
            moved.push(Beat::Clip(id, c.id));
        }
    })?;
    moved.sort_unstable();
    moved.dedup();
    Ok((cmd, moved))
}
