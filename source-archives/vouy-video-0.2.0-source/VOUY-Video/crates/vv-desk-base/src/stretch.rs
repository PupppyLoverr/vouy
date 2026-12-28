//! The stretch of the film that stands in the place of the timeline. The timeline and the tools say it, the strip
//! draws its box there (3.9).

use gpui::{App, Global};

/// Frames of the film, with their fractions.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stretch {
    pub from: f64,
    pub to: f64,
    /// The fewest and the most frames that can be shown at once. The box cannot get narrower or wider than that.
    pub least: f64,
    pub most: f64,
}

impl Stretch {
    /// A stretch that is not zoomed: what a tool works on.
    pub fn fixed(from: i64, to: i64) -> Self {
        let (from, to) = (from as f64, to.max(from) as f64);
        Self { from, to, least: to - from, most: to - from }
    }

    pub fn length(&self) -> f64 {
        self.to - self.from
    }
}

#[derive(Default)]
struct Shown(Vec<(&'static str, Stretch)>);

impl Global for Shown {}

/// Says what is shown: `who` is "timeline" or the id of a tool. A tool that says nothing gets the clip that is
/// selected, or the whole film.
pub fn show(who: &'static str, at: Stretch, cx: &mut App) {
    if of(who, cx) == Some(at) {
        return;
    }
    let list = &mut cx.default_global::<Shown>().0;
    match list.iter_mut().find(|x| x.0 == who) {
        Some(x) => x.1 = at,
        None => list.push((who, at)),
    }
}

/// What this one said last.
pub fn of(who: &str, cx: &App) -> Option<Stretch> {
    cx.try_global::<Shown>()?.0.iter().find(|x| x.0 == who).map(|x| x.1)
}

/// Runs `f` each time somebody says it anew.
pub fn observe<T: 'static>(cx: &mut gpui::Context<T>, mut f: impl FnMut(&mut T, &mut gpui::Context<T>) + 'static) -> gpui::Subscription {
    cx.default_global::<Shown>();
    cx.observe_global::<Shown>(move |me, cx| f(me, cx))
}
