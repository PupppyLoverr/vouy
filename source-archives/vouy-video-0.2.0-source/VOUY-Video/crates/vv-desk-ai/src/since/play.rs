//! "Play what changed": the stretches that changed, one after the other.

use std::time::{Duration, Instant};

use gpui::{App, Context};

use super::column::{Column, Cursor};
use crate::ai_state::Verdict;
use crate::state::{app, transport};

/// After a jump the player may still tell the old place for a moment.
const SETTLE: Duration = Duration::from_millis(400);
/// A slow computer can pass the end of a stretch by this many seconds before the window hears of it.
const LATE: f64 = 1.5;

pub struct Play {
    pub stretches: Vec<(i64, i64)>,
    pub at: usize,
    since: Instant,
}

/// What to do at a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    Stay,
    /// Go to the first frame of this stretch.
    Jump(usize),
    /// The last stretch has ended.
    End,
    /// The person went somewhere else.
    Leave,
}

pub fn what(stretches: &[(i64, i64)], at: usize, frame: i64, late: i64) -> Do {
    let Some((from, to)) = stretches.get(at) else { return Do::End };
    match frame {
        f if f < from - 1 || f > to + late => Do::Leave,
        f if f >= to - 1 && at + 1 < stretches.len() => Do::Jump(at + 1),
        f if f >= to - 1 => Do::End,
        _ => Do::Stay,
    }
}

fn goto(frame: i64, plays: bool, cx: &mut App) {
    transport(cx).update(cx, |t, cx| {
        t.seek(frame, cx);
        if plays {
            t.play(1., cx);
        }
    });
}

impl Column {
    /// Plays from the first stretch, or stops.
    pub fn turn_play(&mut self, cx: &mut Context<Self>) {
        if self.play.is_some() {
            return self.stop_play(true, cx);
        }
        let stretches = self.changes.as_ref().map(|c| c.play(app(cx).read(cx).sequence())).unwrap_or_default();
        let Some((from, _)) = stretches.first().copied() else { return };
        self.play = Some(Play { stretches, at: 0, since: Instant::now() });
        goto(from, true, cx);
        cx.notify();
    }

    fn stop_play(&mut self, pause: bool, cx: &mut Context<Self>) {
        if self.play.take().is_none() {
            return;
        }
        if pause && transport(cx).read(cx).playing {
            transport(cx).update(cx, |t, cx| t.pause(cx));
        }
        // The change that was on the picture is the one to answer.
        let frame = transport(cx).read(cx).frame;
        let sequence = app(cx).read(cx).project.active_sequence;
        let far = |r: &&super::model::Row| r.spans.iter().map(|(a, b)| if frame < *a { a - frame } else { (frame - b + 1).max(0) }).min().unwrap_or(i64::MAX);
        let near = self.changes.as_ref().and_then(|c| c.rows.iter().filter(|r| r.sequence == sequence && r.verdict != Verdict::Undone && !r.spans.is_empty()).min_by_key(|r| (far(r), !r.unsure, r.id)).map(|r| r.id));
        if let Some(id) = near {
            self.point(Cursor::Change(id), cx);
        }
        cx.notify();
    }

    /// The next stretch, or the one before.
    pub fn jump(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(p) = &mut self.play else { return };
        let to = p.at.saturating_add_signed(by).min(p.stretches.len().saturating_sub(1));
        (p.at, p.since) = (to, Instant::now());
        goto(p.stretches[to].0, true, cx);
        cx.notify();
    }

    /// Follows the playhead while the changed stretches play.
    pub fn follow(&mut self, cx: &mut Context<Self>) {
        let Some(p) = &self.play else { return };
        if p.since.elapsed() < SETTLE {
            return cx.notify();
        }
        let (frame, playing, speed) = {
            let t = transport(cx).read(cx);
            (t.frame, t.playing, t.speed)
        };
        let late = app(cx).read(cx).sequence().settings.rate.frames(LATE);
        let todo = what(&p.stretches, p.at, frame, late);
        // The film ends by itself at its last frame, which can be the end of a stretch.
        if !playing || speed <= 0. {
            return self.stop_play(false, cx);
        }
        match todo {
            Do::Stay => {}
            Do::Jump(to) => {
                let from = p.stretches[to].0;
                self.play = self.play.take().map(|p| Play { at: to, since: Instant::now(), ..p });
                // It plays on by itself.
                goto(from, false, cx);
            }
            Do::End => self.stop_play(true, cx),
            Do::Leave => self.stop_play(false, cx),
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_stretch_follows_the_other_and_nothing_between_them_is_played() {
        let s = [(0, 100), (500, 600)];
        assert_eq!(what(&s, 0, 0, 45), Do::Stay);
        assert_eq!(what(&s, 0, 98, 45), Do::Stay);
        assert_eq!(what(&s, 0, 99, 45), Do::Jump(1));
        assert_eq!(what(&s, 0, 130, 45), Do::Jump(1), "a slow computer hears of it late");
        assert_eq!(what(&s, 1, 599, 45), Do::End);
    }

    #[test]
    fn a_hand_on_the_playhead_ends_it() {
        let s = [(0, 100), (500, 600)];
        assert_eq!(what(&s, 0, 300, 45), Do::Leave);
        assert_eq!(what(&s, 1, 20, 45), Do::Leave);
        assert_eq!(what(&[], 0, 20, 45), Do::End);
    }
}
