//! How a part of the window gets into it.
//!
//! Every region is a crate of its own with a `pub fn register(r: &mut Registry)`. The program calls them all once,
//! at the start (`crates/vv-desktop/src/lib.rs`), and the frame reaches a region only through what was registered:
//!
//! ```ignore
//! pub fn register(r: &mut Registry) {
//!     r.part("mixer", |r| {
//!         r.panel(PanelDef { id: "mixer", name: "Mixer", icon: "adjustments", min: (260., 160.), bare: false, make: |window, cx| cx.new(|cx| Mixer::new(window, cx)).into() });
//!         r.command(command("mixer.reset", "Reset the mixer", "Sound", "", |_, cx| ..));
//!     });
//! }
//! ```
//!
//! [`crate::layout::defaults`] says where a panel goes in each workspace. A panel is made once, the first time it is
//! shown, and stays alive when the workspace changes. A panel that the layouts name and no region registered gets a
//! quiet stand-in, so the rest of the window keeps its shape in a program built with only some regions.
//!
//! The seams of the new window stand beside panel, command and settings page: [`ListDef`], [`ToolDef`],
//! [`SideFace`], the centre of the top bar, the bottom line, the strip with its marks, the whole-film view and the
//! switches of the time row. What one region asks of another goes through [`crate::asks`].

use std::collections::HashMap;

use gpui::{AnyView, App, AppContext, Global, IntoElement, Render, SharedString, Window, div, prelude::*};

use crate::commands::{CommandDef, Commands};
use crate::state::Workspace;
use crate::theme::{Sizes, Theme};

/// Makes a view the first time it is needed.
pub type Make = fn(&mut Window, &mut App) -> AnyView;

/// A panel that can be placed in a workspace.
#[derive(Clone, Copy)]
pub struct PanelDef {
    /// Used in saved layouts, so it must not change.
    pub id: &'static str,
    /// What its tab says.
    pub name: &'static str,
    pub icon: &'static str,
    /// The least width and height in pixels.
    pub min: (f32, f32),
    /// Has a toolbar of its own, so it needs no title when it stands alone.
    pub bare: bool,
    pub make: Make,
}

/// A page of the settings window.
#[derive(Clone, Copy)]
pub struct SettingsPage {
    pub id: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
    pub make: Make,
}

/// One of the lists of the left side.
#[derive(Clone, Copy)]
pub struct ListDef {
    /// Kept with the film, so it must not change.
    pub id: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
    /// The command that opens and closes it. Its key stands in the tip.
    pub key: &'static str,
    pub make: Make,
}

/// What the first row of a tool says beside its name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolHead {
    /// What the tool works on, such as the name of a clip or "6 tracks in 3 groups".
    pub on: SharedString,
    /// Its facts, at the right end.
    pub facts: SharedString,
}

/// A tool that takes the place of the timeline.
#[derive(Clone, Copy)]
pub struct ToolDef {
    /// Kept with the film, so it must not change.
    pub id: &'static str,
    pub name: &'static str,
    /// The command that opens and closes it.
    pub key: &'static str,
    /// The list of the left side that goes with it.
    pub list: Option<&'static str>,
    pub head: fn(&App) -> ToolHead,
    pub make: Make,
    /// Its settings for the selection, in the right side.
    pub side: Option<Make>,
}

/// Gets the head of a tool with its name and its facts, and gives it back with more.
pub type Dress = fn(crate::ui::ToolHead, &mut Window, &mut App) -> crate::ui::ToolHead;

/// The kind of thing that is selected, as the right side tells them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Selected {
    Nothing,
    Picture,
    Title,
    Caption,
    Sound,
    Look,
    Camera,
    Track,
    Several,
    /// A file in the list of footage.
    File,
    Transition,
    /// The empty space between two clips of a track.
    Gap,
    Marker,
    Scene,
}

/// One thing that a region can do or put into the film when somebody names it in "Do or find anything": an effect, a
/// transition, a look.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub id: SharedString,
    pub name: SharedString,
    /// What it is, in one word: "Effect", "Transition".
    pub kind: &'static str,
    /// The other words people say for it, in small letters.
    pub words: SharedString,
}

/// The things of one region that are found by name.
#[derive(Clone, Copy)]
pub struct Finds {
    pub all: fn(&App) -> Vec<Named>,
    /// Uses the one with this id on what is selected, as Enter in its list does. It says itself what is missing.
    pub run: fn(&str, &mut Window, &mut App),
}

/// The rows of the right side for one kind of selection.
#[derive(Clone, Copy)]
pub struct SideFace {
    pub selected: Selected,
    pub make: Make,
}

/// The whole film by chapters and scenes, and the column at its right.
#[derive(Clone, Copy)]
pub struct WholeFilm {
    pub view: Make,
    pub column: Make,
}

/// What can stand under the picture in the column of the whole film, in the place of the facts of the chosen scene.
#[derive(Clone, Copy)]
pub struct FilmColumn {
    /// True while it stands there. The first one that says so is shown.
    pub when: fn(&App) -> bool,
    /// All that is under the time row. The picture and its time row are drawn by the whole film.
    pub make: Make,
    /// The stretches of the film to mark on the map, in frames: the changes of an AI, or some of them.
    pub marks: fn(&App) -> Vec<(i64, i64)>,
}

/// A switch in the time row under the picture. A tool adds two at most.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeSwitch {
    /// The tool that brings it. `None` when it is always there.
    pub tool: Option<&'static str>,
    /// The command that turns it. Name, key and whether it is on come from the command.
    pub command: &'static str,
}

/// What a mark on the strip stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    /// A marker or a note.
    Note,
    /// Something a tool points at, such as a black frame.
    Point,
    /// The part an AI holds.
    Held,
}

/// A mark on the strip, in frames of the film. A tick has `from == to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StripMark {
    pub from: i64,
    pub to: i64,
    pub kind: MarkKind,
}

/// Handed to the `register` function of every region.
#[derive(Default)]
pub struct Registry {
    part: &'static str,
    panels: Vec<(&'static str, PanelDef)>,
    pages: Vec<(&'static str, SettingsPage)>,
    settings: Vec<(&'static str, &'static str)>,
    finds: Vec<Finds>,
    commands: Vec<(&'static str, CommandDef)>,
    start: Option<Make>,
    lists: Vec<ListDef>,
    tools: Vec<ToolDef>,
    heads: Vec<(&'static str, Dress)>,
    faces: Vec<SideFace>,
    top_centre: Option<Make>,
    empty_picture: Option<Make>,
    bottom_line: Option<Make>,
    strip: Option<Make>,
    whole_film: Option<WholeFilm>,
    film_columns: Vec<FilmColumn>,
    switches: Vec<TimeSwitch>,
    marks: Vec<fn(&App) -> Vec<StripMark>>,
}

impl Registry {
    /// Runs `register` under a name. Panels, commands and settings pages are listed by the names of their parts, so
    /// the order in which regions register does not show.
    pub fn part(&mut self, name: &'static str, register: fn(&mut Registry)) {
        let outer = std::mem::replace(&mut self.part, name);
        register(self);
        self.part = outer;
    }

    pub fn panel(&mut self, p: PanelDef) {
        self.panels.push((self.part, p));
    }

    pub fn command(&mut self, c: CommandDef) {
        self.commands.push((self.part, c));
    }

    pub fn settings_page(&mut self, p: SettingsPage) {
        self.pages.push((self.part, p));
    }

    /// The name of one setting and the page it stands on, so that "Do or find anything" finds it.
    pub fn setting(&mut self, name: &'static str, page: &'static str) {
        self.settings.push((name, page));
    }

    /// Things that "Do or find anything" finds by name and that are no commands: effects, transitions, looks.
    pub fn finds(&mut self, f: Finds) {
        self.finds.push(f);
    }

    /// The page with new, open and recent films.
    pub fn start_page(&mut self, make: Make) {
        self.start = Some(make);
    }

    pub fn list(&mut self, l: ListDef) {
        self.lists.push(l);
    }

    pub fn tool(&mut self, t: ToolDef) {
        self.tools.push(t);
    }

    /// Adds to the head of a tool what [`ToolHead`] cannot say: its own choices, or its one command at the right end.
    pub fn tool_head(&mut self, tool: &'static str, dress: Dress) {
        self.heads.push((tool, dress));
    }

    pub fn side_face(&mut self, f: SideFace) {
        self.faces.push(f);
    }

    /// What stands in the middle of the top bar.
    pub fn top_centre(&mut self, make: Make) {
        self.top_centre = Some(make);
    }

    /// What stands in the black box of the picture while the film is empty: its format and the choice of its shape.
    pub fn empty_picture(&mut self, make: Make) {
        self.empty_picture = Some(make);
    }

    pub fn bottom_line(&mut self, make: Make) {
        self.bottom_line = Some(make);
    }

    /// The strip under the picture.
    pub fn strip(&mut self, make: Make) {
        self.strip = Some(make);
    }

    pub fn whole_film(&mut self, w: WholeFilm) {
        self.whole_film = Some(w);
    }

    pub fn film_column(&mut self, c: FilmColumn) {
        self.film_columns.push(c);
    }

    pub fn time_switch(&mut self, s: TimeSwitch) {
        self.switches.push(s);
    }

    /// Adds marks to the strip. `marks` is asked each time the strip is drawn.
    pub fn strip_marks(&mut self, marks: fn(&App) -> Vec<StripMark>) {
        self.marks.push(marks);
    }

    /// The ids of the panels added so far.
    pub fn panel_ids(&self) -> Vec<&'static str> {
        self.panels.iter().map(|p| p.1.id).collect()
    }

    /// The commands in the order they are listed: by part, and inside a part as they were added.
    pub fn commands(self) -> Vec<CommandDef> {
        by_part(self.commands)
    }
}

fn by_part<T>(mut list: Vec<(&'static str, T)>) -> Vec<T> {
    list.sort_by_key(|x| x.0);
    list.into_iter().map(|x| x.1).collect()
}

struct Parts {
    list: Vec<PanelDef>,
    /// Panels the layouts name that are not in this build.
    missing: Vec<PanelDef>,
    pages: Vec<SettingsPage>,
    settings: Vec<(&'static str, &'static str)>,
    finds: Vec<Finds>,
    made: HashMap<&'static str, AnyView>,
    start: Option<Make>,
    lists: Vec<ListDef>,
    tools: Vec<ToolDef>,
    heads: Vec<(&'static str, Dress)>,
    faces: Vec<SideFace>,
    top_centre: Option<Make>,
    empty_picture: Option<Make>,
    bottom_line: Option<Make>,
    strip: Option<Make>,
    whole_film: Option<WholeFilm>,
    film_columns: Vec<FilmColumn>,
    switches: Vec<TimeSwitch>,
    marks: Vec<fn(&App) -> Vec<StripMark>>,
}

impl Global for Parts {}

/// The views the frame places that a region draws, with their names for a stand-in.
const PLACES: [(&str, &str); 3] = [("connections", "Connections"), ("monitor", "Picture"), ("timeline", "Timeline")];

/// Stands where a region would be.
struct Missing;

impl Render for Missing {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        Sizes::get(cx).label.on(div()).size_full().flex().items_center().justify_center().text_color(Theme::get(cx).faint).child("Not in this build")
    }
}

fn stand_ins(have: &[PanelDef]) -> Vec<PanelDef> {
    let layouts = Workspace::ALL.map(crate::layout::defaults);
    PLACES
        .iter()
        .filter(|p| layouts.iter().any(|l| l.has(p.0)) && !have.iter().any(|h| h.id == p.0))
        .map(|p| PanelDef { id: p.0, name: p.1, icon: "layout-board", min: (120., 80.), bare: false, make: |_, cx| cx.new(|_| Missing).into() })
        .collect()
}

impl Parts {
    fn of(r: &mut Registry) -> Parts {
        let list = by_part(std::mem::take(&mut r.panels));
        Parts {
            missing: stand_ins(&list),
            list,
            pages: by_part(std::mem::take(&mut r.pages)),
            settings: std::mem::take(&mut r.settings),
            finds: std::mem::take(&mut r.finds),
            made: HashMap::new(),
            start: r.start,
            lists: std::mem::take(&mut r.lists),
            tools: std::mem::take(&mut r.tools),
            heads: std::mem::take(&mut r.heads),
            faces: std::mem::take(&mut r.faces),
            top_centre: r.top_centre,
            empty_picture: r.empty_picture,
            bottom_line: r.bottom_line,
            strip: r.strip,
            whole_film: r.whole_film,
            film_columns: std::mem::take(&mut r.film_columns),
            switches: std::mem::take(&mut r.switches),
            marks: std::mem::take(&mut r.marks),
        }
    }

    fn def(&self, id: &str) -> Option<PanelDef> {
        self.list.iter().chain(&self.missing).find(|p| p.id == id).copied()
    }

    fn side_face(&self, selected: Selected) -> Option<SideFace> {
        self.faces.iter().rev().find(|f| f.selected == selected).copied()
    }

    fn time_switches(&self, tool: Option<&str>) -> Vec<TimeSwitch> {
        let always = self.switches.iter().filter(|s| s.tool.is_none());
        let own = self.switches.iter().filter(|s| tool.is_some() && s.tool == tool);
        always.chain(own).copied().collect()
    }
}

/// Collects what all regions register. Runs once at the start.
pub fn init(register: fn(&mut Registry), cx: &mut App) {
    let mut r = Registry::default();
    register(&mut r);
    let parts = Parts::of(&mut r);
    let mut commands = Commands::default();
    commands.add(crate::commands::built_in());
    commands.add(r.commands());
    cx.set_global(commands);
    cx.set_global(parts);
}

fn parts(cx: &App) -> &Parts {
    cx.global::<Parts>()
}

/// A panel or the stand-in for one.
pub fn def(id: &str, cx: &App) -> Option<PanelDef> {
    parts(cx).def(id)
}

/// True for a panel or a list of this build.
pub fn exists(id: &str, cx: &App) -> bool {
    parts(cx).list.iter().any(|p| p.id == id) || parts(cx).lists.iter().any(|l| l.id == id)
}

/// True for a panel that takes room in a layout: one of this build, or the stand-in for one.
pub fn placed(id: &str, cx: &App) -> bool {
    def(id, cx).is_some()
}

pub fn name(id: &str, cx: &App) -> SharedString {
    def(id, cx).map(|p| p.name.into()).unwrap_or_default()
}

/// The panel itself, made when it is first asked for.
pub fn view(id: &str, window: &mut Window, cx: &mut App) -> Option<AnyView> {
    if let Some(v) = parts(cx).made.get(id) {
        return Some(v.clone());
    }
    let d = def(id, cx)?;
    let v = (d.make)(window, cx);
    cx.global_mut::<Parts>().made.insert(d.id, v.clone());
    Some(v)
}

/// Pages that regions added to the settings.
pub fn settings_pages(cx: &App) -> Vec<SettingsPage> {
    parts(cx).pages.clone()
}

/// What every region offers by name.
pub fn finds(cx: &App) -> Vec<Finds> {
    parts(cx).finds.clone()
}

/// The settings that can be found by name, each with its page.
pub fn settings(cx: &App) -> &[(&'static str, &'static str)] {
    &parts(cx).settings
}

/// The start page, or its stand-in in a build without one.
pub fn start_page(window: &mut Window, cx: &mut App) -> AnyView {
    match parts(cx).start {
        Some(make) => make(window, cx),
        None => cx.new(|_| Missing).into(),
    }
}

/// The lists of the left side, in the order they were added.
pub fn lists(cx: &App) -> Vec<ListDef> {
    parts(cx).lists.clone()
}

pub fn tools(cx: &App) -> Vec<ToolDef> {
    parts(cx).tools.clone()
}

/// What a region adds to the head of its tool.
pub fn tool_head(id: &str, cx: &App) -> Option<Dress> {
    parts(cx).heads.iter().rev().find(|h| h.0 == id).map(|h| h.1)
}

pub fn tool(id: &str, cx: &App) -> Option<ToolDef> {
    parts(cx).tools.iter().find(|t| t.id == id).copied()
}

/// The rows of the right side for a kind of selection. The face added last wins.
pub fn side_face(selected: Selected, cx: &App) -> Option<SideFace> {
    parts(cx).side_face(selected)
}

pub fn top_centre(cx: &App) -> Option<Make> {
    parts(cx).top_centre
}

pub fn empty_picture(cx: &App) -> Option<Make> {
    parts(cx).empty_picture
}

pub fn bottom_line(cx: &App) -> Option<Make> {
    parts(cx).bottom_line
}

pub fn strip(cx: &App) -> Option<Make> {
    parts(cx).strip
}

pub fn whole_film(cx: &App) -> Option<WholeFilm> {
    parts(cx).whole_film
}

/// What stands under the picture in the column of the whole film now. `None` is the chosen scene.
pub fn film_column(cx: &App) -> Option<FilmColumn> {
    parts(cx).film_columns.iter().find(|c| (c.when)(cx)).copied()
}

/// The switches of the time row while `tool` is open: those that are always there, then the tool's own.
pub fn time_switches(tool: Option<&str>, cx: &App) -> Vec<TimeSwitch> {
    parts(cx).time_switches(tool)
}

/// What the regions say to the frame while they are shown: [`set_count`] and [`set_chosen`]. The frame observes it.
#[derive(Default)]
pub struct Said {
    /// How many now, and the most so far.
    counts: HashMap<&'static str, (usize, usize)>,
    chosen: HashMap<&'static str, (SharedString, SharedString)>,
}

impl Global for Said {}

/// How many things a list shows now. It stands after the name of the list.
pub fn set_count(list: &'static str, count: usize, cx: &mut App) {
    if self::count(list, cx) != Some(count) {
        let c = cx.default_global::<Said>().counts.entry(list).or_default();
        *c = (count, count.max(c.1));
    }
}

pub fn count(list: &str, cx: &App) -> Option<usize> {
    cx.try_global::<Said>().and_then(|s| s.counts.get(list)).map(|c| c.0)
}

/// The most a list showed so far, so that its name keeps its place while somebody searches.
pub fn most(list: &str, cx: &App) -> Option<usize> {
    cx.try_global::<Said>().and_then(|s| s.counts.get(list)).map(|c| c.1)
}

/// The thing that is chosen in a tool: its name and one line that says what it is. The right side has them as its
/// head while that tool is open. Without it the head names what is selected in the film.
pub fn set_chosen(tool: &'static str, thing: Option<(SharedString, SharedString)>, cx: &mut App) {
    if chosen(tool, cx) != thing {
        let said = cx.default_global::<Said>();
        match thing {
            Some(t) => said.chosen.insert(tool, t),
            None => said.chosen.remove(tool),
        };
    }
}

pub fn chosen(tool: &str, cx: &App) -> Option<(SharedString, SharedString)> {
    cx.try_global::<Said>().and_then(|s| s.chosen.get(tool).cloned())
}

fn in_order(mut marks: Vec<StripMark>) -> Vec<StripMark> {
    marks.sort_by_key(|m| (m.from, m.to));
    marks
}

/// All marks of the strip, sorted by where they begin.
pub fn strip_marks(cx: &App) -> Vec<StripMark> {
    in_order(parts(cx).marks.iter().flat_map(|f| f(cx)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::command;

    fn nothing(_: &mut Window, _: &mut App) -> AnyView {
        unreachable!()
    }

    fn parts_of(register: fn(&mut Registry)) -> Parts {
        let mut r = Registry::default();
        register(&mut r);
        Parts::of(&mut r)
    }

    #[test]
    fn commands_are_listed_by_part_whatever_the_order_of_the_regions() {
        let mut r = Registry::default();
        r.part("timeline", |r| r.command(command("t.one", "One", "T", "", |_, _| {})));
        r.part("browser", |r| {
            r.command(command("b.one", "One", "B", "", |_, _| {}));
            r.command(command("b.two", "Two", "B", "", |_, _| {}));
        });
        r.command(command("first", "First", "", "", |_, _| {}));
        let ids: Vec<&str> = r.commands().iter().map(|c| c.id).collect();
        assert_eq!(ids, ["first", "b.one", "b.two", "t.one"]);
    }

    #[test]
    fn a_panel_that_is_not_built_gets_a_stand_in() {
        let p = parts_of(|r| r.panel(PanelDef { id: "timeline", name: "Timeline", icon: "", min: (1., 1.), bare: true, make: nothing }));
        assert_eq!(p.missing.len(), crate::layout::PLACED.len() - 1);
        assert!(p.missing.iter().all(|p| p.id != "timeline") && p.def("timeline").is_some_and(|d| d.bare));
        assert_eq!(p.def("monitor").map(|d| d.name), Some("Picture"));
        for w in Workspace::ALL {
            for id in crate::layout::defaults(w).panels() {
                assert!(PLACES.iter().any(|p| p.0 == id), "{id} has no name for its stand-in");
            }
        }
    }

    #[test]
    fn the_start_page_is_missing_until_a_region_brings_it() {
        assert!(parts_of(|_| {}).start.is_none());
        assert!(parts_of(|r| r.start_page(nothing)).start.is_some());
    }

    #[test]
    fn the_pages_of_the_settings_are_listed_by_part() {
        let p = parts_of(|r| {
            r.part("sound", |r| r.settings_page(SettingsPage { id: "sound", name: "Sound", icon: "", make: nothing }));
            r.part("assistant", |r| r.settings_page(SettingsPage { id: "agents", name: "Agents", icon: "", make: nothing }));
        });
        assert_eq!(p.pages.iter().map(|p| p.id).collect::<Vec<_>>(), ["agents", "sound"]);
    }

    #[test]
    fn the_lists_of_the_left_side_keep_their_order() {
        let p = parts_of(|r| {
            r.list(ListDef { id: "footage", name: "Footage", icon: "photo-video", key: "list.footage", make: nothing });
            r.list(ListDef { id: "titles", name: "Titles", icon: "typography", key: "list.titles", make: nothing });
        });
        assert_eq!(p.lists.iter().map(|l| (l.id, l.key)).collect::<Vec<_>>(), [("footage", "list.footage"), ("titles", "list.titles")]);
    }

    #[test]
    fn a_tool_comes_with_its_head_its_list_and_its_side() {
        let p = parts_of(|r| {
            let head = |_: &App| ToolHead { on: "osprey-0412.mov".into(), facts: "3 keyframes".into() };
            r.tool(ToolDef { id: "movement", name: "Movement", key: "tool.movement", list: Some("effects"), head, make: nothing, side: Some(nothing) });
        });
        let t = p.tools.iter().find(|t| t.id == "movement").unwrap();
        assert_eq!((t.name, t.key, t.list, t.side.is_some()), ("Movement", "tool.movement", Some("effects"), true));
        assert_eq!(ToolHead::default().on, "");
    }

    #[test]
    fn the_right_side_takes_the_face_for_what_is_selected() {
        fn older(_: &mut Window, _: &mut App) -> AnyView {
            unreachable!()
        }
        let p = parts_of(|r| {
            r.side_face(SideFace { selected: Selected::Title, make: older });
            r.side_face(SideFace { selected: Selected::Title, make: nothing });
            r.side_face(SideFace { selected: Selected::Nothing, make: nothing });
        });
        assert!(p.side_face(Selected::Title).is_some_and(|f| std::ptr::fn_addr_eq(f.make, nothing as Make)), "the face added last wins");
        assert!(p.side_face(Selected::Nothing).is_some() && p.side_face(Selected::Sound).is_none());
    }

    #[test]
    fn the_centre_of_the_top_bar_is_there_once_it_is_registered() {
        assert!(parts_of(|_| {}).top_centre.is_none());
        assert!(parts_of(|r| r.top_centre(nothing)).top_centre.is_some());
    }

    #[test]
    fn the_bottom_line_is_there_once_it_is_registered() {
        assert!(parts_of(|_| {}).bottom_line.is_none());
        assert!(parts_of(|r| r.bottom_line(nothing)).bottom_line.is_some());
    }

    #[test]
    fn the_strip_is_there_once_it_is_registered() {
        assert!(parts_of(|_| {}).strip.is_none());
        assert!(parts_of(|r| r.strip(nothing)).strip.is_some());
    }

    #[test]
    fn the_whole_film_comes_with_its_column() {
        assert!(parts_of(|_| {}).whole_film.is_none());
        assert!(parts_of(|r| r.whole_film(WholeFilm { view: nothing, column: nothing })).whole_film.is_some());
    }

    #[test]
    fn the_time_row_shows_the_switches_of_the_open_tool() {
        let p = parts_of(|r| {
            r.time_switch(TimeSwitch { tool: Some("colour"), command: "view.before" });
            r.time_switch(TimeSwitch { tool: Some("colour"), command: "view.split" });
            r.time_switch(TimeSwitch { tool: Some("words"), command: "view.captions" });
            r.time_switch(TimeSwitch { tool: None, command: "view.safe_areas" });
        });
        let of = |tool| p.time_switches(tool).iter().map(|s| s.command).collect::<Vec<_>>();
        assert_eq!(of(None), ["view.safe_areas"]);
        assert_eq!(of(Some("colour")), ["view.safe_areas", "view.before", "view.split"]);
        assert_eq!(of(Some("sound")), ["view.safe_areas"]);
    }

    #[test]
    fn marks_on_the_strip_come_from_everyone_in_the_order_of_time() {
        let p = parts_of(|r| {
            r.strip_marks(|_| vec![]);
            r.strip_marks(|_| vec![]);
        });
        assert_eq!(p.marks.len(), 2);
        let note = |at| StripMark { from: at, to: at, kind: MarkKind::Note };
        let held = StripMark { from: 96, to: 480, kind: MarkKind::Held };
        assert_eq!(in_order(vec![note(240), held, note(12)]), [note(12), held, note(240)]);
    }
}
