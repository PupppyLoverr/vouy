//! The levels of the playing film, read from the player.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{App, AppContext, Context, Entity, Global};
use vv_core::Id;

use crate::state::{AppEvent, app, transport};
use crate::ui::PeakHold;

/// Levels of all tracks and of the mix. Nothing else follows the player's levels.
#[derive(Default)]
pub struct Levels {
    tracks: HashMap<Id, PeakHold>,
    master: PeakHold,
    /// The highest peak since the last reset, in dB.
    tops: HashMap<Option<Id>, f32>,
    running: bool,
}

struct Shared(Entity<Levels>);

impl Global for Shared {}

pub fn levels(cx: &mut App) -> Entity<Levels> {
    if let Some(l) = cx.try_global::<Shared>() {
        return l.0.clone();
    }
    let l = cx.new(|cx: &mut Context<Levels>| {
        cx.observe(&transport(cx), |l, t, cx| {
            if t.read(cx).playing {
                l.start(cx);
            }
        })
        .detach();
        cx.subscribe(&app(cx), |l, _, e: &AppEvent, cx| {
            if matches!(e, AppEvent::Opened) {
                l.reset(cx);
            }
        })
        .detach();
        Levels::default()
    });
    cx.set_global(Shared(l.clone()));
    l
}

const TICK: Duration = Duration::from_millis(33);

impl Levels {
    /// Follows the player until it stops and the meters have come to rest.
    fn start(&mut self, cx: &mut Context<Self>) {
        if self.running {
            return;
        }
        self.running = true;
        cx.spawn(async move |this, cx| {
            let mut last = Instant::now();
            loop {
                cx.background_executor().timer(TICK).await;
                let dt = last.elapsed().as_secs_f32();
                last = Instant::now();
                let go = this.update(cx, |l, cx| {
                    let playing = transport(cx).read(cx).playing;
                    let moving = l.feed(&app(cx).read(cx).session.player().levels(), dt);
                    l.running = playing || moving;
                    cx.notify();
                    l.running
                });
                if !go.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    fn feed(&mut self, now: &vv_engine::audio::Levels, dt: f32) -> bool {
        for id in now.tracks.keys() {
            self.tracks.entry(*id).or_default();
        }
        let mut moving = self.master.feed(now.master, dt);
        for (id, m) in &mut self.tracks {
            moving |= m.feed(now.tracks.get(id).copied().unwrap_or_default(), dt);
            let top = self.tops.entry(Some(*id)).or_insert(-120.);
            *top = m.peak[0].max(m.peak[1]).max(*top);
        }
        let top = self.tops.entry(None).or_insert(-120.);
        *top = self.master.peak[0].max(self.master.peak[1]).max(*top);
        moving
    }

    pub fn of(&self, track: Option<Id>) -> PeakHold {
        track.map_or(self.master, |t| self.tracks.get(&t).copied().unwrap_or_default())
    }

    /// The highest peak since the last reset, in dB.
    pub fn top(&self, track: Option<Id>) -> f32 {
        self.tops.get(&track).copied().unwrap_or(-120.)
    }

    /// Puts out all clip lights and forgets the highest peaks.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.tops.clear();
        self.master.clipped = false;
        self.tracks.values_mut().for_each(|m| m.clipped = false);
        cx.notify();
    }
}
