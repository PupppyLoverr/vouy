//! What an AI can be given now: the four choices of "It gets", from the selection, the marks and the playhead.

use gpui::{App, Bounds, Pixels, SharedString, Window};
use vv_core::{Id, Sequence, control};

use super::{Control, at_work};
use crate::ai_state::{self, AgentAtWork, Area, Gets};
use crate::connections::own;
use crate::registry::Selected;
use crate::state::{AppState, app};
use crate::ui::{Item, Place, item, open_menu};

/// The part a choice means now, or why it cannot be chosen.
pub fn means(gets: Gets, s: &AppState) -> Result<Area, &'static str> {
    let q = s.sequence();
    match gets {
        Gets::Film => Ok(Area::Film),
        Gets::Scene if q.scenes.is_empty() => Err("The film has no scenes"),
        Gets::Scene => {
            let picked = s.selection.scene.or_else(|| {
                let clip = s.selection.clips.last().and_then(|id| q.find_clip(*id))?;
                q.scene_at(clip.1.start).map(|x| x.id)
            });
            picked.filter(|id| q.scene(*id).is_some()).or_else(|| q.scene_at(s.playhead()).map(|x| x.id)).map(Area::Scene).ok_or("The playhead is in no scene")
        }
        Gets::Tracks => {
            let mut tracks: Vec<Id> = q.tracks.iter().filter(|t| t.clips.iter().any(|c| s.selection.clips.contains(&c.id)) || s.selection.track == Some(t.id)).map(|t| t.id).collect();
            tracks.dedup();
            if tracks.is_empty() { Err("Select a clip or a track first") } else { Ok(Area::Tracks(tracks)) }
        }
        Gets::Range => s.marked().map(|(start, end)| Area::Range { start, end }).ok_or("Mark In and Out first"),
    }
}

fn setting(s: &AppState) -> Gets {
    match s.session.control_defaults().gets {
        control::Gets::Film => Gets::Film,
        control::Gets::Scene => Gets::Scene,
        control::Gets::Tracks => Gets::Tracks,
        control::Gets::Range => Gets::Range,
    }
}

/// The other AI that holds something of this part. Two never hold the same.
pub fn holder<'a>(area: &Area, who: &str, others: &'a [AgentAtWork], q: &Sequence) -> Option<&'a AgentAtWork> {
    let (from, to) = area.span(q)?;
    others.iter().filter(|a| a.holds() && a.who != who).find(|a| {
        let same_track = area.tracks().zip(a.gets.tracks()).is_none_or(|(x, y)| x.iter().any(|t| y.contains(t)));
        same_track && a.stretches(q).iter().any(|(start, end)| *start < to && from < *end)
    })
}

/// Why this part cannot be given to an AI now, when another one holds something of it.
pub fn free(area: Area, who: &str, s: &AppState, cx: &App) -> Result<Area, &'static str> {
    if holder(&area, who, &ai_state::current(cx).agents, s.sequence()).is_none() { Ok(area) } else { Err("Another AI holds a part of it") }
}

/// The part a choice means now, or why the person cannot give it to the built-in AI.
pub fn can(gets: Gets, s: &AppState, cx: &App) -> Result<Area, &'static str> {
    means(gets, s).and_then(|a| free(a, control::ASSISTANT, s, cx))
}

/// From so many scenes on a request rarely means all of them, so the scene at the playhead comes before the whole film.
pub const MANY_SCENES: usize = 8;

/// The setting, and before it the scene in a long film whose setting is the whole of it.
fn wanted(setting: Gets, scenes: usize) -> Vec<Gets> {
    match setting {
        Gets::Film if scenes >= MANY_SCENES => vec![Gets::Scene, Gets::Film],
        g => vec![g],
    }
}

/// The first of these choices that the person can give, or the first that means something.
fn pick(list: &[Gets], s: &AppState, cx: &App) -> Option<Gets> {
    list.iter().find(|g| can(**g, s, cx).is_ok()).or_else(|| list.iter().find(|g| means(**g, s).is_ok())).copied()
}

/// The choice the sheet begins with: the setting, or else the smallest one that is possible now.
pub fn first(s: &AppState, cx: &App) -> Gets {
    let mut list = wanted(setting(s), s.sequence().scenes.len());
    if list.len() > 1 {
        // What the person marked or picked says more than where the playhead stands.
        list.splice(0..0, [Gets::Range]);
    }
    list.extend([Gets::Range, Gets::Tracks, Gets::Scene]);
    pick(&list, s, cx).unwrap_or(Gets::Film)
}

/// What a request from the field gets: what the person chose at its chip, or the setting, or else the scene at the
/// playhead, or the whole film.
pub fn for_request(cx: &App) -> Area {
    let s = app(cx).read(cx);
    let chosen = cx.try_global::<Control>().and_then(|c| c.part.clone()).filter(|(_, then)| *then == s.selection).map(|(area, _)| area);
    let mut list = wanted(setting(s), s.sequence().scenes.len());
    list.push(Gets::Scene);
    chosen.or_else(|| means(pick(&list, s, cx)?, s).ok()).unwrap_or(Area::Film)
}

/// Whether the next request gets less than the whole film, which it could have as well.
pub fn less_than_film(cx: &App) -> bool {
    let s = app(cx).read(cx);
    let held = cx.try_global::<Control>().is_none_or(|c| c.part.is_none()) && at_work(cx).iter().any(|a| a.who == control::ASSISTANT);
    !held && for_request(cx) != Area::Film && can(Gets::Film, s, cx).is_ok()
}

/// The next request gets the whole film.
pub fn whole_film(cx: &mut App) {
    let selection = app(cx).read(cx).selection.clone();
    cx.global_mut::<Control>().part = Some((Area::Film, selection));
}

/// What a request gets, for its chip: "scene 33". While that AI holds a part the words go to that work.
pub fn goes_to(about: bool, cx: &App) -> Option<SharedString> {
    let s = app(cx).read(cx);
    let held = at_work(cx).into_iter().find(|a| a.who == control::ASSISTANT).map(|a| a.gets);
    let chosen = cx.try_global::<Control>().is_some_and(|c| c.part.is_some());
    let area = held.filter(|_| !chosen).unwrap_or_else(|| for_request(cx));
    let about = match s.selected() {
        (Selected::Nothing, ..) => String::new(),
        _ if !about => String::new(),
        (_, thing, _) => format!(", about {thing}"),
    };
    Some(format!("{}{about}", area.words(s.sequence())).into())
}

/// The menu of the chip.
pub fn choose(chip: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    if own::answers(cx).is_none() {
        return;
    }
    let s = app(cx).read(cx);
    let (now, selection) = (for_request(cx), s.selection.clone());
    let items: Vec<Item> = Gets::ALL
        .into_iter()
        .map(|g| {
            let area = can(g, s, cx);
            let why = area.as_ref().err().map(|w| (*w).into());
            let entry = match area.clone().ok() {
                Some(area) => {
                    let (note, on) = (area.means(s.sequence()), area == now);
                    let selection = selection.clone();
                    item(g.words(), move |_, cx| {
                        cx.global_mut::<Control>().part = Some((area.clone(), selection.clone()));
                        cx.refresh_windows();
                    })
                    .note(note)
                    .checked(on)
                }
                None => item(g.words(), |_, _| {}),
            };
            entry.off(why).into()
        })
        .collect();
    open_menu(Place::Above(chip), items, window, cx);
    crate::ui::name_top("It gets", cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_in_a_long_film_begins_with_the_scene() {
        assert_eq!(wanted(Gets::Film, MANY_SCENES), [Gets::Scene, Gets::Film]);
        assert_eq!(wanted(Gets::Film, MANY_SCENES - 1), [Gets::Film], "a short film is one piece of work");
        assert_eq!(wanted(Gets::Range, 40), [Gets::Range], "what the person set themselves stays first");
    }
}
