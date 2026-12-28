//! Colour (6.3): the colour settings of the selected clips. Their parts are words in the head of the tool, and the clips
//! before and after stand above them.

pub mod compare;
pub mod grade;
pub mod graph;
pub mod key;
pub mod matching;
pub mod near;
pub mod rows;
pub mod stills;
pub mod tool;

use gpui::{App, Global, SharedString, Window};
use vv_core::Command;

use super::looks::gallery;
pub use super::looks::store;
use super::looks::store::Stack;
use crate::commands::{self, command};
use crate::registry::Registry;
use crate::state::app;
use crate::ui::{Item, Phase, Place, ToolHead, choice, command_item, icon_button, item, named_command_button, open_menu, tabs};

/// The name of the tool, kept with the film.
pub const TOOL: &str = "colour";

pub fn register(r: &mut Registry) {
    crate::asks::colour::answer(crate::asks::colour::Answers { is_picking: compare::is_picking, over_picture: |cx| Some(compare::over_picture(cx)) });
    r.tool_head(TOOL, dress);
    let some = |cx: &App| !grade::targets(app(cx).read(cx)).is_empty();
    let coloured = |cx: &App| grade::targets(app(cx).read(cx)).first().is_some_and(|c| !grade::parts(c).is_empty());
    r.command(
        command("colour.bypass", "Before", "Colour", "eye-off", |_, cx| compare::compare(cx).update(cx, |c, cx| c.toggle_before(cx)))
            .needs_so(|cx| why_no_before(cx).is_none(), |cx| why_no_before(cx).unwrap_or_default().into())
            .checked(compare::is_before),
    );
    r.command(
        command("colour.off", "Switch the colour of the clip off or on", "Colour", "power", |_, cx| {
            let clips = grade::targets(app(cx).read(cx));
            let label = if clips.iter().any(|c| !grade::is_bypassed(c)) { "Switch the colour off" } else { "Switch the colour on" };
            app(cx).update(cx, |s, cx| _ = s.edit_all(label, grade::bypass(&clips), cx));
        })
        .needs(coloured, "This clip has no colour settings yet"),
    );
    r.command(command("colour.copy", "Copy the grade", "Colour", "copy", |_, cx| copy(cx)).when(coloured));
    r.command(
        command("colour.paste", "Paste the grade", "Colour", "clipboard-plus", |_, cx| paste(cx))
            .when(|cx| cx.has_global::<Copied>() && !grade::targets(app(cx).read(cx)).is_empty()),
    );
    r.command(
        command("colour.same_source", "Give the grade to all clips of this file", "Colour", "copy-plus", |_, cx| to_same_source(cx))
            .when(|cx| grade::targets(app(cx).read(cx)).first().is_some_and(|c| !grade::same_source(app(cx).read(cx), c).is_empty())),
    );
    r.command(
        command("colour.reset", "Reset the grade", "Colour", "restore", |_, cx| {
            grade::slide("Reset the colour settings", Phase::Done, cx, |c, _, _| {
                grade::parts(c).into_iter().map(|e| Command::RemoveEffect { effect: e.id }).collect()
            })
        })
        .when(coloured),
    );
    r.command(command("colour.save_look", "Save the grade as a look", "Colour", "save", gallery::save_grade).when(coloured));
    r.command(
        command("colour.still", "Keep this frame as a still", "Colour", "camera", |_, cx| stills::grab(cx))
            .needs(|cx| app(cx).read(cx).sequence().duration() > 0, "The film has no clip yet"),
    );
    r.command(
        command("colour.compare", "Split", "Colour", "layout-columns", |_, cx| {
            compare::compare(cx).update(cx, |c, cx| c.toggle(compare::With::Before, cx))
        })
        .when(|cx| compare::is_ready() && !grade::targets(app(cx).read(cx)).is_empty())
        .checked(|cx| compare::is_split(cx) && compare::still_on(cx).is_none()),
    );
    r.command(command("colour.reference", "Match to this frame", "Colour", "target", |_, cx| matching::refer_to_frame(cx)).when(some));
    r.command(
        command("colour.match", "Match the selected clips to the reference", "Colour", "target", |_, cx| matching::run(cx))
            .when(|cx| matching::has_reference(cx) && !grade::targets(app(cx).read(cx)).is_empty()),
    );
    for (id, name, icon, after, run) in [
        ("colour.match_before", "Match to the clip before", "arrow-left", false, (|_, cx| matching::match_to_next(false, cx)) as fn(&mut Window, &mut App)),
        ("colour.match_after", "Match to the clip after", "arrow-right", true, |_, cx| matching::match_to_next(true, cx)),
    ] {
        let c = command(id, name, "Colour", icon, run);
        r.command(if after {
            c.needs(|cx| near::beside(app(cx).read(cx), true).is_some(), "No clip with a picture comes after this one")
        } else {
            c.needs(|cx| near::beside(app(cx).read(cx), false).is_some(), "No clip with a picture comes before this one")
        });
    }
    for (id, name, run) in [
        ("colour.basic", "Show the basic controls", (|_, cx| open_part(Part::Wheels, cx)) as fn(&mut Window, &mut App)),
        ("colour.wheels", "Show the colour wheels", |_, cx| open_part(Part::Wheels, cx)),
        ("colour.curves", "Show the curves", |_, cx| open_part(Part::Curves, cx)),
        ("colour.hue", "Show the curves by hue", |_, cx| open_part(Part::ByHue, cx)),
        ("colour.key", "Show the colour key", |_, cx| open_part(Part::OneColour, cx)),
        ("colour.detail", "Show the detail controls", |_, cx| open_part(Part::Detail, cx)),
        ("colour.matching", "Show Match", |_, cx| open_part(Part::Match, cx)),
        ("colour.lut", "Show the LUTs", |_, cx| app(cx).update(cx, |s, cx| s.show_list("looks", cx))),
    ] {
        r.command(command(id, name, "Colour", "color-filter", run));
    }
}

/// Why "Before" has nothing to show (6.0): it leaves out what the open tool does to the clip.
fn why_no_before(cx: &App) -> Option<&'static str> {
    let s = app(cx).read(cx);
    let clips = grade::targets(s);
    if clips.is_empty() {
        return Some("No clip with a picture is selected or at the playhead");
    }
    if s.frame.tool.as_deref() == Some("effects") {
        return clips.iter().all(|c| c.effects.is_empty()).then_some("This clip has no effects yet");
    }
    clips.iter().all(|c| grade::parts(c).is_empty()).then_some("This clip has no colour settings yet")
}

/// Copied colour settings.
struct Copied(Stack);

impl Global for Copied {}

fn copy(cx: &mut App) {
    if let Some(c) = grade::targets(app(cx).read(cx)).first() {
        let stack = grade::copy(c);
        cx.set_global(Copied(stack));
        app(cx).update(cx, |_, cx| cx.notify());
    }
}

fn paste(cx: &mut App) {
    let Some(stack) = cx.try_global::<Copied>().map(|c| c.0.clone()) else { return };
    grade::slide("Paste the colour settings", Phase::Done, cx, move |c, _, _| grade::paste(&stack, c));
}

fn to_same_source(cx: &mut App) {
    let state = app(cx);
    let s = state.read(cx);
    let Some(from) = grade::targets(s).into_iter().next() else { return };
    let stack = grade::copy(&from);
    let others = grade::same_source(s, &from);
    let list = others.iter().flat_map(|c| grade::paste(&stack, c)).collect();
    let n = others.len();
    if state.update(cx, |s, cx| s.edit_all("Give the colour to clips of this file", list, cx)).is_some() {
        crate::ui::toast(crate::ui::Tone::Good, format!("{n} more {} these colour settings now.", if n == 1 { "clip has" } else { "clips have" }), cx);
    }
}

/// The parts of the tool, in the order of its head.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Part {
    #[default]
    Wheels,
    Curves,
    ByHue,
    OneColour,
    Detail,
    Match,
}

impl Part {
    pub const ALL: [Part; 6] = [Part::Wheels, Part::Curves, Part::ByHue, Part::OneColour, Part::Detail, Part::Match];

    pub fn name(self) -> &'static str {
        match self {
            Part::Wheels => "Wheels",
            Part::Curves => "Curves",
            Part::ByHue => "By hue",
            Part::OneColour => "One colour",
            Part::Detail => "Detail",
            Part::Match => "Match",
        }
    }

    /// The effects a part works with.
    pub fn kinds(self) -> &'static [&'static str] {
        match self {
            Part::Wheels => &["color", "wheels"],
            Part::Curves => &["curves"],
            Part::ByHue => &["hue_curves"],
            Part::OneColour => &["qualifier", "chroma_key"],
            Part::Detail => &grade::DETAIL,
            Part::Match => &["match"],
        }
    }
}

/// The part that is open. Commands change it too.
#[derive(Default)]
struct Open(Part);

impl Global for Open {}

pub fn open_now(cx: &App) -> Part {
    cx.try_global::<Open>().map(|o| o.0).unwrap_or_default()
}

/// Brings the tool in sight with this part.
pub fn open_part(p: Part, cx: &mut App) {
    cx.set_global(Open(p));
    app(cx).update(cx, |s, cx| {
        if s.frame.tool.as_deref() != Some(TOOL) {
            s.show_tool(TOOL, cx);
        }
        cx.notify();
    });
}

/// The head: its parts, "Paste settings" and a menu for the whole colour of the clip.
fn dress(head: ToolHead, _: &mut Window, cx: &mut App) -> ToolHead {
    let on = Part::ALL.iter().position(|p| *p == open_now(cx)).unwrap_or(0);
    head.choices(tabs("colour-parts", Part::ALL.map(|p| choice(p.name())).into(), on, |i, _, cx| open_part(Part::ALL[i], cx)))
        .fact(icon_button("colour-more", "dots").tip("More for this colour").on_open(|b, window, cx| {
            let items = menu(cx);
            open_menu(Place::BelowEnd(b), items, window, cx);
        }))
        .fact(named_command_button("edit.paste_attributes", cx).ghost().with_key())
}

fn menu(cx: &App) -> Vec<Item> {
    let part = open_now(cx);
    let (kinds, name) = (part.kinds(), part.name());
    let clip = grade::targets(app(cx).read(cx)).into_iter().next();
    let run = clip.as_ref().and_then(|c| store::run_of(c));
    let there: Vec<bool> = clip.iter().flat_map(|c| kinds.iter().filter_map(|k| grade::find(c, run.as_ref(), k)).map(|e| e.enabled)).collect();
    let on = there.iter().any(|e| *e);
    let why = there.is_empty().then(|| SharedString::from(format!("{name} changes nothing on this clip yet")));
    let label = if on || there.is_empty() { format!("Switch {name} off") } else { format!("Switch {name} on") };
    let step = label.clone();
    let switch = item(label, move |_, cx| {
        grade::slide(&step, Phase::Done, cx, move |c, run, _| {
            kinds.iter().filter_map(|k| grade::find(c, run, k)).map(|e| Command::EnableEffect { effect: e.id, enabled: !on }).collect()
        })
    });
    let back = item(format!("Set {name} back"), move |_, cx| {
        grade::slide(&format!("Set {name} back"), Phase::Done, cx, move |c, run, _| grade::reset(c, run, kinds))
    });
    let mut items = vec![switch.icon("power").off(why.clone()).into(), back.icon("restore").off(why).into(), Item::Line];
    let more = ["colour.off", "colour.copy", "colour.paste", "colour.same_source", "-", "colour.save_look", "colour.still", "-", "colour.reset"];
    items.extend(more.map(|c| if c == "-" { Item::Line } else { named(c, cx) }));
    items
}

/// The menu row of a command, but "Switch the colour off" says which way it goes.
fn named(id: &'static str, cx: &App) -> Item {
    if id != "colour.off" {
        return command_item(id, cx);
    }
    let off = grade::targets(app(cx).read(cx)).first().is_some_and(|c| grade::is_bypassed(c));
    let label = if off { "Switch the whole colour on" } else { "Switch the whole colour off" };
    item(label, move |window, cx| commands::run(id, window, cx)).icon("power").off(commands::why(id, cx)).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::registry;

    #[test]
    fn parts_only_name_real_effects() {
        for p in Part::ALL {
            for k in p.kinds().iter().filter(|k| **k != "halation") {
                assert!(registry::effect(k).is_some(), "{k}");
            }
        }
    }
}
