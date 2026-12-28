//! Every action of the program, by id. The menu, buttons, keys and the field "Do or find anything" all run commands
//! from this list, so an action has one name, one icon and one key everywhere.
//!
//! The names are the words of section 9 of `docs/design.md`, the keys those of section 10. A region adds its own
//! commands with `registry.command(..)` in its `register` function, see [`crate::registry`]. The name and the
//! heading the design gives such a command stand in [`WORDS`], so that every name of the program can be read here.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use gpui::{App, Global, SharedString, Window};
use vv_core::edit::Edge;
use vv_core::model::{Speed, TrackRole};

use crate::edits::Place;
use crate::asks::{browser, monitor, palette, settings, since, timeline};
use crate::state::{AppState, Page, Tool, Transport, app, transport};
use crate::ui::{Tone, Why, stale_message, toast};
use crate::{files, prefs, registry, window};

/// Runs the command with this id. Shortcuts are bound to it.
#[derive(Clone, PartialEq, Eq, Debug, gpui::Action)]
#[action(namespace = vouy, no_json)]
pub struct Do(pub &'static str);

/// One action.
#[derive(Clone)]
pub struct CommandDef {
    /// `group.name`, never shown.
    pub id: &'static str,
    /// What menus and the palette show. Starts with a verb where it can.
    pub name: &'static str,
    /// The heading in the palette and on the shortcut page.
    pub group: &'static str,
    /// A file name from `assets/icons`, or empty.
    pub icon: &'static str,
    pub run: fn(&mut Window, &mut App),
    pub enabled: fn(&App) -> bool,
    /// What is missing while it cannot run. [`why`] gives it.
    need: Need,
    /// For things that are on or off.
    pub checked: Option<fn(&App) -> bool>,
}

/// What a command says while it cannot run.
#[derive(Clone, Copy)]
enum Need {
    /// It can always run.
    Nothing,
    /// [`CommandDef::when`] was given without a reason: [`REASONS`] has it, or nobody does.
    Unsaid,
    Say(&'static str),
    Ask(fn(&App) -> SharedString),
}

/// Makes a command that is always possible. Narrow it with [`CommandDef::needs`].
pub fn command(id: &'static str, name: &'static str, group: &'static str, icon: &'static str, run: fn(&mut Window, &mut App)) -> CommandDef {
    CommandDef { id, name, group, icon, run, enabled: |_| true, need: Need::Nothing, checked: None }
}

impl CommandDef {
    /// It can run while `f` is true. Give the reason why not as well: [`CommandDef::needs`].
    pub fn when(mut self, f: fn(&App) -> bool) -> Self {
        (self.enabled, self.need) = (f, Need::Unsaid);
        self
    }

    /// It can run while `f` is true, and otherwise this is what is missing: "Select a clip first". The words have no
    /// stop at the end. They stand in the tip of its buttons and menu rows and in the message after its key.
    pub fn needs(mut self, f: fn(&App) -> bool, why: &'static str) -> Self {
        (self.enabled, self.need) = (f, Need::Say(why));
        self
    }

    /// The same, where what is missing depends on the film.
    pub fn needs_so(mut self, f: fn(&App) -> bool, why: fn(&App) -> SharedString) -> Self {
        (self.enabled, self.need) = (f, Need::Ask(why));
        self
    }

    /// It needs an open film and nothing more.
    pub fn in_film(self) -> Self {
        self.needs(editor, A_FILM)
    }

    /// False for a command that can be off and has no reason to give, here or in [`REASONS`].
    pub fn gives_reasons(&self) -> bool {
        !matches!(self.need, Need::Unsaid) || listed_reason(self.id).is_some()
    }

    pub fn checked(mut self, f: fn(&App) -> bool) -> Self {
        self.checked = Some(f);
        self
    }
}

/// The name and the heading of commands that a region registers: id, name, heading. An empty heading leaves the
/// command where [`HEADINGS`] puts it.
pub const WORDS: &[(&str, &str, &str)] = &[
    ("open.assistant", "Open the talk", "AI"),
    ("assistant.ask", "Ask about the selection", ""),
    ("assistant.activity", "Since", ""),
    ("assistant.generate", "Make a picture or a clip", ""),
    ("assistant.stop", "Stop the answer of the AI", ""),
    ("connections.servers", "Servers the AI may use", ""),
    ("connections.providers", "Services that make pictures and sound", ""),
    ("connections.model", "The built-in AI", ""),
    ("connections.permissions", "What an AI may do outside the film", ""),
    ("colour.bypass", "Before", ""),
    ("colour.compare", "Split", ""),
    ("colour.copy", "Copy the colour settings", ""),
    ("colour.paste", "Paste the colour settings", ""),
    ("colour.same_source", "Give the colour settings to all clips of this file", ""),
    ("colour.reset", "Reset the colour settings", ""),
    ("colour.save_look", "Save as a look", ""),
    ("colour.match", "Match the selected clips to that frame", ""),
    ("colour.basic", "Show the first rows of Colour", ""),
    ("colour.wheels", "Show the wheels", ""),
    ("colour.key", "Show One colour", ""),
    ("colour.lut", "Show the looks from files", ""),
    ("colour.detail", "Show the detail", ""),
    ("looks.add", "Add a look from a file", ""),
    ("inspector.key_scale", "Keyframe the size", ""),
    ("nodes.make", "Turn the row into a graph", ""),
    ("nodes.remove", "Show it as a row", ""),
    ("nodes.arrange", "Tidy the graph", ""),
    ("effects.show_motion", "Show moves", ""),
    ("picture.cut_off", "Crop the picture by hand", ""),
    ("picture.tall", "Show the shape 9:16 on the picture", ""),
    ("picture.portrait", "Show the shape 4:5 on the picture", ""),
    ("picture.square", "Show the shape 1:1 on the picture", ""),
    ("library.sounds", "Sounds in the library", ""),
    ("library.music", "Music in the library", ""),
    ("library.titles", "Titles in the library", ""),
    ("library.templates", "Templates in the library", ""),
    ("keys.ease", "Make keyframes arrive and leave softly", ""),
    ("keys.hold", "Keep the value until the next keyframe", ""),
    ("keys.reverse", "Put the keyframes backwards in time", ""),
    ("keys.graph", "Rows or curves", ""),
    ("layers.three_d", "Switch depth on or off", ""),
    ("layers.motion_blur", "Switch blur of movement on or off", ""),
    ("sound.mix", "Match, duck and put sounds in step", ""),
    ("sound.record", "Record a voice", ""),
    ("sound.record_now", "Start or stop recording", ""),
    ("captions.show", "Show the spoken words", ""),
];

const A_FILM: &str = "Open a film first";
const A_CLIP: &str = "Select a clip first";
const FOOTAGE: &str = "Select footage first";
const NO_CLIP: &str = "The film has no clip yet";
const PICTURE: &str = "Select a clip with a picture first";
const GRADED: &str = "Select a clip that has colour settings first";
const EFFECTS: &str = "Select a clip that has effects first";
const MOVES: &str = "Select a clip that has keyframes first";
const A_KEYFRAME: &str = "Select a keyframe first";
const LAYER: &str = "Select a clip on a picture track first";
const SOUND: &str = "Select a clip that has sound first";
const GRAPH: &str = "Select a clip whose effects are a graph first";

/// What is missing for the commands of regions that are off and do not say it themselves with [`CommandDef::needs`]:
/// an id, or the first part of ids with its dot, and the words. A whole id counts before a part.
pub const REASONS: &[(&str, &str)] = &[
    ("assistant.", A_FILM),
    ("captions.", A_FILM),
    ("export.", A_FILM),
    ("library.", A_FILM),
    ("colour.", PICTURE),
    ("colour.bypass", GRADED),
    ("colour.copy", GRADED),
    ("colour.reset", GRADED),
    ("colour.save_look", GRADED),
    ("colour.paste", "Copy the colour settings of a clip first, then select another"),
    ("colour.same_source", "Select a clip whose file is in other clips too"),
    ("colour.still", NO_CLIP),
    ("colour.match", "Choose the frame to match first, then select clips"),
    ("inspector.", PICTURE),
    ("inspector.effects_on", EFFECTS),
    ("inspector.effects_copy", EFFECTS),
    ("inspector.effects_paste", "Copy the effects of a clip first, then select another"),
    ("inspector.effects_remove", EFFECTS),
    ("nodes.", GRAPH),
    ("nodes.make", "Select a clip whose effects stand in a row first"),
    ("effects.again", "No effect was used yet"),
    ("effects.layer", "Use an effect on a picture first"),
    ("keys.", A_KEYFRAME),
    ("keys.toggle", A_CLIP),
    ("keys.animate", A_CLIP),
    ("keys.select_all", MOVES),
    ("keys.fit", MOVES),
    ("layers.", LAYER),
    ("mixer.mute", "Select a sound track first"),
    ("mixer.solo", "Select a sound track first"),
    ("mixer.clear_solo", "No track is on solo or muted"),
    ("sound.", SOUND),
    ("sound.beats", "The film has no sound yet"),
    ("sound.cut_to_beat", "The film has no sound yet"),
];

fn listed_reason(id: &str) -> Option<&'static str> {
    let whole = REASONS.iter().find(|r| r.0 == id);
    whole.or_else(|| REASONS.iter().find(|r| r.0.ends_with('.') && id.starts_with(r.0))).map(|r| r.1)
}

/// The headings of version 0.1.0 that regions still give, and the heading of the design for each.
pub const HEADINGS: &[(&str, &str)] = &[
    ("Assistant", "AI"),
    ("Connections", "AI"),
    ("Agents", "AI"),
    ("Inspector", "Effects and settings"),
    ("Effects", "Effects and settings"),
    ("Nodes", "Effects and settings"),
    ("Keyframes", "Movement"),
    ("Layers", "Movement"),
    ("Captions", "Words and captions"),
    ("Multicam", "Cameras"),
    ("Workspaces", "Tools"),
];

/// Two ids that were two commands with one name and are one command now (10.2): the old id and the one that stays.
pub const ALIASES: &[(&str, &str)] = &[("inspector.key_before", "keys.previous"), ("inspector.key_after", "keys.next")];

/// Other words that people say for a command, from other editors and from daily speech: the id, and the words in small
/// letters with commas between them. "Do or find anything" finds the command by them and shows its own name. The words
/// may be some that section 9 of the design does not use, as nobody reads them here.
pub const ALSO: &[(&str, &str)] = &[
    ("clip.cut", "cut, split, razor, blade, slice, chop, divide"),
    ("clip.cut_all", "split all, razor all, cut everything"),
    ("clip.trim_start", "trim, cut the beginning, remove the start, shorten"),
    ("clip.trim_end", "trim, cut the end, remove the end, shorten"),
    ("edit.ripple_delete", "delete and close the gap, remove, extract clip"),
    ("edit.delete", "remove, erase, clear"),
    ("edit.duplicate", "clone, copy again"),
    ("edit.paste_attributes", "paste attributes, copy settings to other clips, sync settings"),
    ("clip.close_gaps", "remove gaps, delete gaps, black gaps, empty space"),
    ("clip.speed", "slow motion, slow down, slowmo, speed up, fast forward, time lapse, faster, slower, retime"),
    ("clip.reverse", "reverse, rewind, backwards"),
    ("clip.freeze", "still, hold frame, pause the picture"),
    ("clip.unlink", "detach audio, separate audio, detach sound, unlink audio"),
    ("clip.link", "attach audio, attach sound"),
    ("clip.nest", "compound clip, precompose, group into one"),
    ("clip.transition", "crossfade, dissolve, fade between clips, cross dissolve"),
    ("clip.title", "text, add text, words on the picture, heading"),
    ("clip.enable", "disable, hide clip, mute clip"),
    ("clip.swap", "replace media, replace footage"),
    ("file.export", "render, save as mp4, save video, share, deliver, youtube, download, publish, check the film, film check"),
    ("file.import", "import, upload, add media, add files, open video"),
    ("file.still", "screenshot, snapshot, thumbnail, save picture, grab still"),
    ("file.project_settings", "resolution, aspect ratio, frame rate, fps, project settings, sequence settings, vertical, 4k, size of the film"),
    ("file.missing", "find the file again, relink, offline media, lost, moved files, red dot"),
    ("file.collect", "archive, move to another computer, backup, back up"),
    ("file.export_timeline", "xml, edl, premiere, resolve, final cut"),
    ("file.import_timeline", "xml, edl, premiere, resolve, final cut"),
    ("file.import_captions", "srt, vtt, import subtitles"),
    ("file.new", "new project, start over"),
    ("file.open", "open project"),
    ("app.settings", "preferences, options"),
    ("app.quit", "exit"),
    ("help.shortcuts", "shortcuts, keyboard shortcuts, hotkeys"),
    ("captions.make", "subtitles, auto captions, transcribe, automatic subtitles, speech to text"),
    ("captions.style", "subtitle style, caption font"),
    ("captions.clean", "remove silence, remove silences, filler words, remove ums, jump cuts, remove pauses, cut silence"),
    ("captions.publish", "youtube, chapters, thumbnail, cover, description, timestamps, credits, upload"),
    ("open.words", "transcript, edit by text, script, text based editing"),
    ("sound.record", "voiceover, voice over, narration, microphone"),
    ("workspace.sound", "volume, loudness, mixer, denoise, noise, equalizer, eq, audio, fade audio"),
    ("mixer.mute", "silence the track, turn off sound"),
    ("mixer.reach_target", "normalize, normalise, loudness for youtube, level the sound"),
    ("workspace.colour", "color, grade, color correction, brightness, contrast, saturation, exposure, white balance"),
    ("colour.match", "color match, match color"),
    ("workspace.motion", "animate, animation, keyframes, zoom in, pan, ken burns, motion, picture in picture"),
    ("open.masks", "tracking, motion tracking, blur a face, hide a face, censor, rotoscope"),
    ("open.effects", "filters, video effects"),
    ("inspector.arrange", "split screen, collage, picture in picture, pip, side by side"),
    ("inspector.fill", "remove black bars, crop to fill, zoom to fill, crop"),
    ("inspector.fit", "show the whole picture, letterbox"),
    ("picture.cut_off", "crop"),
    ("open.cameras", "multicam, multi camera, angles"),
    ("cameras.make", "multicam, sync cameras, sync audio"),
    ("open.library", "stock music, royalty free music, sound effects, stickers"),
    ("assistant.generate", "text to video, text to image, ai video, generate"),
    ("connections.model", "api key, connect claude, chatgpt, model"),
    ("connections.agents", "mcp, claude code"),
    ("mark.marker", "bookmark, flag"),
    ("view.fullscreen", "cinema, watch"),
    ("timeline.snap", "magnet"),
    ("make.first_cut", "make a film, first cut, rough cut, auto edit, automatic edit, make a video, montage, trailer"),
    ("make.moments", "highlights, best parts, make shorts, make clips, find highlights, shorts, reels"),
    ("make.tall", "reframe, vertical, tiktok, reels, shorts, portrait, 9:16, auto reframe"),
    ("make.square", "reframe, 1:1, instagram"),
    ("make.wide", "reframe, horizontal, landscape, 16:9"),
    ("sound.cut_to_beat", "beat sync, on the beat, music video, cut to music"),
    ("edit.undo", "go back, step back"),
];

/// The other words for a command. Empty when it has none.
pub fn also(id: &str) -> &'static str {
    ALSO.iter().find(|a| a.0 == id).map_or("", |a| a.1)
}

/// The id a command is listed under. An id that was merged into another gives that one.
pub fn canonical(id: &str) -> &str {
    ALIASES.iter().find(|a| a.0 == id).map_or(id, |a| a.1)
}

/// The ids of [`built_in`]. A region cannot take one of them: the command that stands here stays.
fn fixed() -> &'static HashSet<&'static str> {
    static FIXED: OnceLock<HashSet<&'static str>> = OnceLock::new();
    FIXED.get_or_init(|| built_in().into_iter().map(|c| c.id).collect())
}

/// All commands, in the order they are listed.
#[derive(Default)]
pub struct Commands {
    list: Vec<CommandDef>,
    by_id: HashMap<&'static str, usize>,
}

impl Global for Commands {}

impl Commands {
    /// Adds commands, each with the name and the heading of the design. One with an id that a region added before
    /// replaces it. One with an id of this file, or with an id that was merged into another, is left out.
    pub fn add(&mut self, commands: impl IntoIterator<Item = CommandDef>) {
        for mut c in commands {
            if canonical(c.id) != c.id || (self.by_id.contains_key(c.id) && fixed().contains(c.id)) {
                continue;
            }
            if let Some(w) = WORDS.iter().find(|w| w.0 == c.id) {
                c.name = w.1;
                if !w.2.is_empty() {
                    c.group = w.2;
                }
            }
            if let Some(h) = HEADINGS.iter().find(|h| h.0 == c.group) {
                c.group = h.1;
            }
            match self.by_id.get(c.id) {
                Some(i) => self.list[*i] = c,
                None => {
                    self.by_id.insert(c.id, self.list.len());
                    self.list.push(c);
                }
            }
        }
    }
}

/// The commands of this file and `more`, as the program lists them. For tests and for what is written from the list.
pub fn listed(more: impl IntoIterator<Item = CommandDef>) -> Vec<CommandDef> {
    let mut all = Commands::default();
    all.add(built_in());
    all.add(more);
    all.list
}

fn find<'a>(id: &str, cx: &'a App) -> Option<&'a CommandDef> {
    let c = cx.try_global::<Commands>()?;
    c.by_id.get(canonical(id)).map(|i| &c.list[*i])
}

/// Every command.
pub fn all(cx: &App) -> &[CommandDef] {
    cx.try_global::<Commands>().map_or(&[], |c| &c.list)
}

/// The fixed form of an id read from a file, or `None` when no command has it.
pub fn known(id: &str, cx: &App) -> Option<&'static str> {
    find(id, cx).map(|c| c.id)
}

/// What is missing while the command cannot run now, without a stop at the end. `None` while it can. Give it to a
/// control or a menu row in the place of yes or no: `button(..).off(commands::why(id, cx))`.
pub fn why(id: &str, cx: &App) -> Why {
    let Some(c) = find(id, cx) else { return Some("Not in this build".into()) };
    if (c.enabled)(cx) {
        return None;
    }
    Some(match c.need {
        _ if !editor(cx) => A_FILM.into(),
        Need::Ask(f) => f(cx),
        Need::Say(text) => text.into(),
        _ => listed_reason(c.id).unwrap_or("Not possible now").into(),
    })
}

/// Whether the key of a command does something now, so that a hint may name it.
pub fn works(id: &str, cx: &App) -> bool {
    find(id, cx).is_some_and(|c| (c.enabled)(cx))
}

/// Icon, whether it can run now, and whether it is on.
pub fn look(id: &str, cx: &App) -> (SharedString, bool, bool) {
    find(id, cx).map_or_else(Default::default, |c| (c.icon.into(), (c.enabled)(cx), c.checked.is_some_and(|f| f(cx))))
}

pub fn name(id: &str, cx: &App) -> SharedString {
    find(id, cx).map(|c| c.name.into()).unwrap_or_else(|| SharedString::from(id.to_string()))
}

/// Whether the command switches something on and off.
pub fn is_switch(id: &str, cx: &App) -> bool {
    find(id, cx).is_some_and(|c| c.checked.is_some())
}

/// Runs a command. One that is not possible now says in a line what is missing. The start page is the exception: it
/// is itself the way to a film, so a key that needs one says nothing there.
pub fn run(id: &str, window: &mut Window, cx: &mut App) {
    let Some(run) = find(id, cx).map(|c| c.run) else { return };
    match why(id, cx) {
        None => {
            let before = app(cx).read(cx).project.clone();
            run(window, cx);
            if !std::sync::Arc::ptr_eq(&before, &app(cx).read(cx).project) {
                stale_message(cx);
            }
        }
        Some(why) if editor(cx) => toast(Tone::Info, format!("{why}."), cx),
        Some(_) => {}
    }
}

fn with(cx: &mut App, f: impl FnOnce(&mut AppState, &mut gpui::Context<AppState>)) {
    app(cx).update(cx, f);
}

fn play(cx: &mut App, f: impl FnOnce(&mut Transport, &mut gpui::Context<Transport>)) {
    transport(cx).update(cx, f);
}

fn editor(cx: &App) -> bool {
    app(cx).read(cx).page == Page::Editor
}

fn clips(cx: &App) -> bool {
    editor(cx) && !app(cx).read(cx).selection.clips.is_empty()
}

fn anything(cx: &App) -> bool {
    let s = app(cx).read(cx);
    let sel = &s.selection;
    editor(cx)
        && (!sel.clips.is_empty()
            || sel.transition.is_some()
            || sel.marker.is_some()
            || sel.gap.is_some()
            || !sel.keys.is_empty()
            || (s.area == "media" && !sel.media.is_empty()))
}

fn media(cx: &App) -> bool {
    editor(cx) && !app(cx).read(cx).selection.media.is_empty()
}

fn in_browser(cx: &App) -> bool {
    app(cx).read(cx).area == "media"
}

fn tool(cx: &mut App, t: Tool) {
    with(cx, |s, cx| s.set_tool(t, cx));
}

fn is_tool(cx: &App, t: Tool) -> bool {
    app(cx).read(cx).tool == t
}

fn has_tool(cx: &App, id: &str) -> bool {
    editor(cx) && registry::tool(id, cx).is_some()
}

fn is_open(cx: &App, id: &str) -> bool {
    app(cx).read(cx).frame.tool.as_deref() == Some(id)
}

/// Export is off while the film has no clip (3.5).
fn can_export(cx: &App) -> bool {
    has_tool(cx, "export") && app(cx).read(cx).has_clips()
}

fn is_list(cx: &App, id: &str) -> bool {
    let s = app(cx).read(cx);
    s.frame.left && s.frame.list == id
}

/// The key of a list. A list that shows a part of the library also turns the library to that part.
fn turn_list(id: &str, part: Option<&str>, window: &mut Window, cx: &mut App) {
    with(cx, |s, cx| s.turn_list(id, cx));
    if let Some(part) = part.filter(|_| is_list(cx, id)) {
        run(part, window, cx);
    }
}

fn step(cx: &mut App, frames: i64) {
    play(cx, |p, cx| {
        if p.playing {
            p.pause(cx);
        }
        let to = p.frame + frames;
        p.scrub(to, cx);
    });
    timeline::reveal_playhead(cx);
}

fn seek(cx: &mut App, to: i64) {
    play(cx, |p, cx| p.scrub(to, cx));
    timeline::reveal_playhead(cx);
}

fn second(cx: &App) -> i64 {
    app(cx).read(cx).sequence().settings.rate.nominal()
}

fn place(cx: &mut App, p: Place) {
    with(cx, |s, cx| {
        let m = s.selection.media.clone();
        s.place_media(&m, p, None, cx);
    });
}

fn track(cx: &mut App, role: TrackRole) {
    with(cx, |s, cx| s.add_track_in(role, cx));
}

fn groups(cx: &mut App, open: bool, all: bool) {
    with(cx, |s, cx| s.turn_groups(open, all, cx));
}

/// What a command says that waits for the part of the program that will do it.
fn not_yet(cx: &mut App, why: &str) {
    toast(Tone::Info, format!("Not yet. {why}"), cx);
}

fn not_in_film(cx: &App) -> Option<SharedString> {
    (!editor(cx)).then(|| A_FILM.into())
}

fn a_change(cx: &App) -> bool {
    editor(cx) && since::no_change(cx).is_none()
}

fn no_change(cx: &App) -> SharedString {
    not_in_film(cx).or(since::no_change(cx)).unwrap_or_default()
}

fn ai_edits(cx: &App) -> bool {
    app(cx).read(cx).page == crate::state::Page::Editor && crate::ai_state::current(cx).agents.iter().any(|a| a.holds())
}

macro_rules! toggles {
    ($field:ident) => {
        (|_: &mut Window, cx: &mut App| prefs::set(cx, |p| p.$field = !p.$field), |cx: &App| prefs::get(cx).$field)
    };
}

/// A command that opens a tool in the place of the timeline and closes it again (6.0).
macro_rules! opens {
    ($tool:literal, $id:literal, $name:literal, $icon:literal) => {
        command($id, $name, "Tools", $icon, |_, cx| with(cx, |s, cx| s.turn_tool($tool, cx))).needs(|cx| has_tool(cx, $tool), concat!("This version cannot open ", $name, " yet")).checked(|cx| is_open(cx, $tool))
    };
}

/// A command that opens a list of the left side and closes the side again (3.6).
macro_rules! lists {
    ($list:literal, $id:literal, $name:literal, $icon:literal, $part:expr) => {
        command($id, $name, "View", $icon, |w, cx| turn_list($list, $part, w, cx)).in_film().checked(|cx| is_list(cx, $list))
    };
}

/// The two commands of each camera: a cut to it, and the part under the playhead changed to it (6.8).
macro_rules! cameras {
    ($($n:literal)*) => {
        [
            $(command(concat!("angle.", $n), concat!("Cut to camera ", $n), "Cameras", "", |_, cx| {
                let at = crate::asks::cameras::lands(cx);
                with(cx, |s, cx| s.switch_angle($n - 1, at, cx))
            }).in_film(),)*
            $(command(concat!("angle.change_", $n), concat!("Change this part to camera ", $n), "Cameras", "", |_, cx| with(cx, |s, cx| s.change_angle($n - 1, cx))).in_film(),)*
        ]
    };
}

/// The commands of the program that need no region: files, edits, marks, playing, the frame and its tools.
pub fn built_in() -> Vec<CommandDef> {
    let on = |id, name, group, icon, (run, is): (fn(&mut Window, &mut App), fn(&App) -> bool)| command(id, name, group, icon, run).checked(is);
    let mut v = vec![
        command("file.new", "New empty film", "File", "file-plus", |w, cx| files::guard(w, cx, |w, cx| files::new_project(w, cx))),
        command("file.open", "Open a film", "File", "folder-open", |w, cx| files::guard(w, cx, |w, cx| files::open(w, cx))),
        command("file.save", "Save", "File", "save", |w, cx| files::save(w, cx)).in_film(),
        command("file.save_as", "Save as", "File", "save", |w, cx| files::save_as(w, cx)).in_film(),
        command("file.close", "Close the film", "File", "dashboard", |w, cx| files::guard(w, cx, |_, cx| with(cx, |s, cx| s.set_page(Page::Start, cx))))
            .in_film(),
        command("file.import", "Add footage", "File", "import", |w, cx| files::import_media(w, cx)),
        command("file.import_folder", "Add a folder", "File", "folder", |w, cx| files::import_folder(w, cx)),
        command("file.import_timeline", "Open a timeline from another editor", "File", "import", |w, cx| files::import_timeline(w, cx)),
        command("file.import_captions", "Add captions from a file", "File", "captions", |w, cx| files::import_captions(w, cx)).in_film(),
        command("file.export_timeline", "Export the timeline for another editor", "File", "transfer", |w, cx| files::export_timeline(w, cx)).in_film(),
        command("file.still", "Save the current frame", "File", "camera", |w, cx| files::save_still(w, cx)).in_film(),
        command("file.collect", "Collect the files of the film", "File", "package", |w, cx| files::collect(w, cx)).in_film(),
        command("file.missing", "Look for missing files in a folder", "File", "folder", files::relink_folder).in_film().needs(files::any_missing, "No file is missing"),
        command("file.export", "Export", "File", "export", |_, cx| with(cx, |s, cx| s.show_tool("export", cx))).needs(can_export, NO_CLIP),
        command("file.project_settings", "Film settings", "File", "adjustments", |w, cx| files::project_settings(w, cx)).in_film(),
        command("app.settings", "Settings", "File", "settings", |w, cx| if settings::view(cx).is_some() { settings::close(w, cx) } else { settings::open(None, w, cx) }),
        command("app.quit", "Quit", "File", "power", |w, cx| files::guard(w, cx, |_, cx| window::quit(cx))),
        //
        // With something in the hand it gives that up, as Esc does.
        command("edit.undo", "Undo", "Edit", "undo", |w, cx| if !crate::ui::cancel_drag(w, cx) { with(cx, |s, cx| s.undo(cx)) }).needs_so(|cx| editor(cx) && (crate::ui::dragging(cx) || app(cx).read(cx).can_undo()), |cx| app(cx).read(cx).nothing_to_undo()),
        command("edit.redo", "Redo", "Edit", "redo", |_, cx| with(cx, |s, cx| s.redo(cx))).needs(|cx| editor(cx) && app(cx).read(cx).can_redo(), "Nothing of yours was undone"),
        command("edit.history", "Undo history", "Edit", "history", |w, cx| window::open_history(w, cx)).in_film(),
        command("edit.cut", "Cut", "Edit", "cut", |_, cx| with(cx, |s, cx| s.cut(cx))).needs(clips, A_CLIP),
        command("edit.copy", "Copy", "Edit", "copy", |_, cx| with(cx, |s, cx| _ = s.copy(cx))).needs(clips, A_CLIP),
        command("edit.paste", "Paste", "Edit", "clipboard", |_, cx| with(cx, |s, cx| s.paste(false, cx))).needs(|cx| editor(cx) && crate::edits::can_paste(cx), "Nothing is copied yet"),
        command("edit.paste_insert", "Paste and insert", "Edit", "clipboard-plus", |_, cx| with(cx, |s, cx| s.paste(true, cx)))
            .needs(|cx| editor(cx) && crate::edits::can_paste(cx), "Nothing is copied yet"),
        command("edit.paste_attributes", "Paste settings", "Edit", "clipboard-list", |w, cx| match crate::asks::inspector::answered() {
            true => crate::asks::inspector::paste_settings(w, cx),
            false => with(cx, |s, cx| s.paste_attributes(cx)),
        })
            .needs(|cx| clips(cx) && crate::edits::can_paste(cx), "Copy a clip first, then select another"),
        command("edit.duplicate", "Duplicate", "Edit", "copy-plus", |_, cx| with(cx, |s, cx| s.duplicate(cx))).needs(clips, A_CLIP),
        command("edit.delete", "Delete", "Edit", "trash", |w, cx| {
            if in_browser(cx) {
                browser::remove_selected(w, cx);
            } else {
                with(cx, |s, cx| s.delete(false, cx));
            }
        })
        .needs(anything, "Nothing is selected"),
        command("edit.ripple_delete", "Ripple delete", "Edit", "backspace", |_, cx| with(cx, |s, cx| s.delete(true, cx))).needs(anything, "Nothing is selected"),
        command("edit.select_all", "Select all", "Edit", "select-all", |_, cx| {
            if in_browser(cx) { browser::select_all(cx) } else { with(cx, |s, cx| s.select_all(cx)) }
        })
        .in_film(),
        command("edit.select_none", "Select nothing", "Edit", "deselect", |_, cx| with(cx, |s, cx| _ = s.clear_selection(cx))).in_film(),
        command("edit.select_forward", "Select everything after the playhead", "Edit", "chevrons-right", |_, cx| with(cx, |s, cx| s.select_forward(cx)))
            .in_film(),
        command("edit.select_at_playhead", "Select the clip at the playhead", "Edit", "focus", |_, cx| with(cx, |s, cx| s.select_under_playhead(cx)))
            .in_film(),
        command("edit.rename", "Rename", "Edit", "pencil", |w, cx| {
            if in_browser(cx) {
                browser::rename_selected(w, cx);
            } else if !crate::asks::timeline::rename(w, cx) {
                files::rename_clip(w, cx);
            }
        })
        .needs(|cx| if in_browser(cx) { media(cx) } else { clips(cx) || app(cx).read(cx).selection.track.is_some() }, "Select a clip, track or file first"),
        //
        command("clip.cut", "Cut at the playhead", "Clip", "scissors", |_, cx| {
            with(cx, |s, cx| {
                let at = s.playhead();
                s.cut_at(at, false, cx);
            })
        })
        .in_film(),
        command("clip.cut_all", "Cut all tracks at the playhead", "Clip", "scissors", |_, cx| {
            with(cx, |s, cx| {
                let at = s.playhead();
                s.cut_at(at, true, cx);
            })
        })
        .in_film(),
        command("clip.trim_start", "Ripple trim start to the playhead", "Clip", "arrow-bar-to-right", |_, cx| {
            with(cx, |s, cx| s.trim_to_playhead(Edge::Start, true, cx))
        })
        .in_film(),
        command("clip.trim_end", "Ripple trim end to the playhead", "Clip", "arrow-bar-to-left", |_, cx| {
            with(cx, |s, cx| s.trim_to_playhead(Edge::End, true, cx))
        })
        .in_film(),
        command("clip.trim_start_gap", "Trim start to the playhead", "Clip", "", |_, cx| with(cx, |s, cx| s.trim_to_playhead(Edge::Start, false, cx)))
            .in_film(),
        command("clip.trim_end_gap", "Trim end to the playhead", "Clip", "", |_, cx| with(cx, |s, cx| s.trim_to_playhead(Edge::End, false, cx))).in_film(),
        command("clip.extend", "Extend edit to the playhead", "Clip", "arrows-horizontal", |_, cx| with(cx, |s, cx| s.extend_to_playhead(cx))).needs(clips, A_CLIP),
        command("clip.lift", "Lift", "Clip", "", |_, cx| with(cx, |s, cx| s.lift(cx))).in_film(),
        command("clip.extract", "Extract", "Clip", "", |_, cx| with(cx, |s, cx| s.extract(cx))).in_film(),
        command("clip.close_gaps", "Close all gaps", "Clip", "arrows-minimize", |_, cx| with(cx, |s, cx| s.close_gaps(cx))).in_film(),
        command("clip.enable", "Switch the clip on or off", "Clip", "eye", |_, cx| with(cx, |s, cx| s.toggle_enabled(cx))).needs(clips, A_CLIP),
        command("clip.link", "Link picture and sound", "Clip", "link", |_, cx| with(cx, |s, cx| s.link(true, cx))).needs(clips, A_CLIP),
        command("clip.unlink", "Unlink picture and sound", "Clip", "unlink", |_, cx| with(cx, |s, cx| s.link(false, cx))).needs(clips, A_CLIP),
        command("clip.group", "Group", "Clip", "", |_, cx| with(cx, |s, cx| s.group(true, cx))).needs(clips, A_CLIP),
        command("clip.ungroup", "Ungroup", "Clip", "", |_, cx| with(cx, |s, cx| s.group(false, cx))).needs(clips, A_CLIP),
        command("clip.nest", "Nest clips", "Clip", "stack", |_, cx| with(cx, |s, cx| s.nest(cx))).needs(clips, A_CLIP),
        command("clip.transition", "Add the standard transition", "Clip", "transition", |_, cx| with(cx, |s, cx| s.add_transition("cross_dissolve", cx)))
            .in_film(),
        command("clip.speed", "Change speed", "Clip", "gauge", |w, cx| files::change_speed(w, cx)).needs(clips, A_CLIP),
        command("clip.reverse", "Play backwards", "Clip", "arrow-back-up", |_, cx| {
            with(cx, |s, cx| {
                let Some((_, c)) = s.primary() else { return };
                let speed = Speed { reverse: !c.speed.reverse, ..c.speed.clone() };
                s.set_speed(speed, true, cx);
            })
        })
        .needs(clips, A_CLIP),
        command("clip.freeze", "Freeze frame at the playhead", "Clip", "snowflake", |_, cx| with(cx, |s, cx| s.freeze(cx))).in_film(),
        command("clip.nudge_left", "Move one frame left", "Clip", "", |_, cx| with(cx, |s, cx| s.nudge(-1, cx))).in_film(),
        command("clip.nudge_right", "Move one frame right", "Clip", "", |_, cx| with(cx, |s, cx| s.nudge(1, cx))).in_film(),
        command("clip.nudge_left_more", "Move several frames left", "Clip", "", |_, cx| {
            let n = prefs::get(cx).nudge_frames;
            with(cx, |s, cx| s.nudge(-n, cx))
        })
        .in_film(),
        command("clip.nudge_right_more", "Move several frames right", "Clip", "", |_, cx| {
            let n = prefs::get(cx).nudge_frames;
            with(cx, |s, cx| s.nudge(n, cx))
        })
        .in_film(),
        command("clip.track_up", "Move to the track above", "Clip", "arrow-up", |_, cx| with(cx, |s, cx| s.move_to_track(true, cx))).needs(clips, A_CLIP),
        command("clip.track_down", "Move to the track below", "Clip", "arrow-down", |_, cx| with(cx, |s, cx| s.move_to_track(false, cx))).needs(clips, A_CLIP),
        command("clip.insert", "Insert from footage", "Clip", "row-insert-bottom", |_, cx| place(cx, Place::Insert)).needs(media, FOOTAGE),
        command("clip.overwrite", "Overwrite from footage", "Clip", "replace", |_, cx| place(cx, Place::Overwrite)).needs(media, FOOTAGE),
        command("clip.append", "Add to the end from footage", "Clip", "plus", |_, cx| place(cx, Place::Append)).needs(media, FOOTAGE),
        command("clip.on_top", "Place on top from footage", "Clip", "layers", |_, cx| place(cx, Place::OnTop)).needs(media, FOOTAGE),
        command("clip.title", "Add a title", "Clip", "text", |_, cx| with(cx, |s, cx| s.add_title(cx))).in_film(),
        command("clip.adjustment", "Add an adjustment layer", "Clip", "adjustments", |_, cx| with(cx, |s, cx| s.add_adjustment(cx))).in_film(),
        //
        command("mark.in", "Mark In", "Mark", "", |_, cx| {
            with(cx, |s, cx| {
                let at = s.playhead();
                s.mark(false, at, cx);
            })
        })
        .in_film(),
        command("mark.out", "Mark Out", "Mark", "", |_, cx| {
            with(cx, |s, cx| {
                let at = s.playhead();
                s.mark(true, at, cx);
            })
        })
        .in_film(),
        command("mark.clip", "Mark the clip", "Mark", "", |_, cx| with(cx, |s, cx| s.mark_clip(cx))).in_film(),
        command("mark.clear", "Clear In and Out", "Mark", "", |_, cx| with(cx, |s, cx| s.set_marks(None, None, cx)))
            .needs(|cx| editor(cx) && app(cx).read(cx).marked().is_some(), "In and Out are not set"),
        command("mark.go_in", "Go to In", "Mark", "", |_, cx| {
            let to = app(cx).read(cx).sequence().mark_in;
            seek(cx, to.unwrap_or(0))
        })
        .in_film(),
        command("mark.go_out", "Go to Out", "Mark", "", |_, cx| {
            let s = app(cx).read(cx).sequence().clone();
            seek(cx, s.mark_out.unwrap_or(s.duration()) - 1)
        })
        .in_film(),
        command("mark.marker", "Add a marker", "Mark", "bookmark", |_, cx| with(cx, |s, cx| s.add_marker(cx))).in_film(),
        command("mark.edit_marker", "Edit the marker", "Mark", "pencil", |w, cx| files::edit_marker(w, cx))
            .needs(|cx| editor(cx) && app(cx).read(cx).selection.marker.is_some(), "Select a marker first"),
        command("mark.next_marker", "Go to the next marker", "Mark", "", |_, cx| {
            let at = transport(cx).read(cx).frame;
            let to = app(cx).read(cx).sequence().markers.iter().map(|m| m.frame).filter(|f| *f > at).min();
            if let Some(to) = to {
                seek(cx, to)
            }
        })
        .in_film(),
        command("mark.prev_marker", "Go to the marker before", "Mark", "", |_, cx| {
            let at = transport(cx).read(cx).frame;
            let to = app(cx).read(cx).sequence().markers.iter().map(|m| m.frame).filter(|f| *f < at).max();
            if let Some(to) = to {
                seek(cx, to)
            }
        })
        .in_film(),
        command("scene.new", "New scene from In to Out", "Mark", "", |_, cx| with(cx, |s, cx| s.new_scene(cx))).in_film(),
        command("scene.cut", "Cut the scene here", "Mark", "", |_, cx| with(cx, |s, cx| s.cut_scene(cx))).in_film(),
        command("scene.join", "Join with the next scene", "Mark", "", |_, cx| with(cx, |s, cx| s.join_scenes(cx))).in_film(),
        command("chapter.new", "New chapter here", "Mark", "", |_, cx| with(cx, |s, cx| s.new_chapter(cx))).in_film(),
        //
        command("play.toggle", "Play or stop", "Playback", "play", |_, cx| play(cx, |p, cx| p.toggle(cx))).in_film(),
        command("play.reverse", "Play backwards, faster each time", "Playback", "rewind-backward", |_, cx| play(cx, |p, cx| p.shuttle(false, cx))).in_film(),
        command("play.stop", "Stop", "Playback", "stop", |_, cx| play(cx, |p, cx| p.pause(cx))).in_film(),
        command("play.forward", "Play forwards, faster each time", "Playback", "rewind-forward", |_, cx| play(cx, |p, cx| p.shuttle(true, cx))).in_film(),
        command("play.prev_frame", "One frame back", "Playback", "chevron-left", |_, cx| step(cx, -1)).in_film(),
        command("play.next_frame", "One frame on", "Playback", "chevron-right", |_, cx| step(cx, 1)).in_film(),
        command("play.back_second", "One second back", "Playback", "chevrons-left", |_, cx| {
            let n = second(cx);
            step(cx, -n)
        })
        .in_film(),
        command("play.on_second", "One second on", "Playback", "chevrons-right", |_, cx| {
            let n = second(cx);
            step(cx, n)
        })
        .in_film(),
        command("play.start", "Go to the start", "Playback", "track-prev", |_, cx| seek(cx, 0)).in_film(),
        command("play.end", "Go to the end", "Playback", "track-next", |_, cx| {
            let to = app(cx).read(cx).sequence().duration();
            seek(cx, to)
        })
        .in_film(),
        command("play.prev_edit", "Go to the cut before", "Playback", "skip-back", |_, cx| with(cx, |s, cx| s.go_to_edit(false, cx))).in_film(),
        command("play.next_edit", "Go to the next cut", "Playback", "skip-forward", |_, cx| with(cx, |s, cx| s.go_to_edit(true, cx))).in_film(),
        command("play.loop", "Loop", "Playback", "repeat", |_, cx| {
            play(cx, |p, cx| {
                let on = !p.looping;
                p.set_looping(on, cx)
            })
        })
        .in_film()
        .checked(|cx| transport(cx).read(cx).looping),
        command("play.mute", "Mute the monitor", "Playback", "volume-mute", |_, cx| {
            play(cx, |p, cx| {
                let on = !p.muted;
                p.set_muted(on, cx)
            })
        })
        .in_film()
        .checked(|cx| transport(cx).read(cx).muted),
        command("play.go_to", "Go to a timecode", "Playback", "clock", |_, cx| monitor::type_timecode(cx)).in_film(),
        //
        command("workspace.edit", "Back to the timeline", "Tools", "timeline", |w, cx| {
            settings::close(w, cx);
            with(cx, |s, cx| {
                s.leave_tool(cx);
                s.set_area("timeline", cx);
            });
            // A list of the left side gives the keys back: the shell takes them when nothing has the focus.
            w.blur(cx);
        })
        .needs(|cx| editor(cx) || settings::view(cx).is_some(), A_FILM),
        opens!("settings", "open.settings", "All settings", "adjustments"),
        opens!("effects", "open.effects", "Effects", "effects"),
        opens!("colour", "workspace.colour", "Colour", "palette"),
        opens!("sound", "workspace.sound", "Sound", "volume"),
        opens!("movement", "workspace.motion", "Movement", "keyframe"),
        opens!("words", "open.words", "Words", "message"),
        opens!("masks", "open.masks", "Masks and tracking", "mask"),
        opens!("cameras", "open.cameras", "Cameras", "video"),
        opens!("library", "open.library", "Library", "package"),
        command("workspace.deliver", "Export, the view", "Tools", "export", |_, cx| with(cx, |s, cx| s.turn_tool("export", cx)))
            .needs(can_export, NO_CLIP)
            .checked(|cx| is_open(cx, "export")),
        command("tool.select", "Selection tool", "Tools", "pointer", |_, cx| tool(cx, Tool::Select)).in_film().checked(|cx| is_tool(cx, Tool::Select)),
        command("tool.trim", "Smart trim tool", "Tools", "tool-trim", |_, cx| tool(cx, Tool::Trim)).in_film().checked(|cx| is_tool(cx, Tool::Trim)),
        command("tool.blade", "Blade tool", "Tools", "blade", |_, cx| tool(cx, Tool::Blade)).in_film().checked(|cx| is_tool(cx, Tool::Blade)),
        command("tool.ripple", "Ripple trim tool", "Tools", "tool-ripple", |_, cx| tool(cx, Tool::Ripple)).in_film().checked(|cx| is_tool(cx, Tool::Ripple)),
        command("tool.roll", "Roll tool", "Tools", "tool-roll", |_, cx| tool(cx, Tool::Roll)).in_film().checked(|cx| is_tool(cx, Tool::Roll)),
        command("tool.slip", "Slip tool", "Tools", "tool-slip", |_, cx| tool(cx, Tool::Slip)).in_film().checked(|cx| is_tool(cx, Tool::Slip)),
        command("tool.slide", "Slide tool", "Tools", "tool-slide", |_, cx| tool(cx, Tool::Slide)).in_film().checked(|cx| is_tool(cx, Tool::Slide)),
        command("tool.range", "Range tool", "Tools", "tool-range", |_, cx| tool(cx, Tool::Range)).in_film().checked(|cx| is_tool(cx, Tool::Range)),
        command("tool.hand", "Hand tool", "Tools", "hand", |_, cx| tool(cx, Tool::Hand)).in_film().checked(|cx| is_tool(cx, Tool::Hand)),
        command("tool.zoom", "Zoom tool", "Tools", "zoom-in", |_, cx| tool(cx, Tool::Zoom)).in_film().checked(|cx| is_tool(cx, Tool::Zoom)),
        //
        command("timeline.zoom_in", "Zoom in", "Timeline", "zoom-in", |_, cx| timeline::zoom(cx, 1.6)).in_film(),
        command("timeline.zoom_out", "Zoom out", "Timeline", "zoom-out", |_, cx| timeline::zoom(cx, 1. / 1.6)).in_film(),
        command("timeline.fit", "Fit the timeline", "Timeline", "arrow-autofit-width", |_, cx| timeline::fit(cx)).in_film(),
        command("timeline.fit_selection", "Zoom to the selection", "Timeline", "zoom-in-area", |_, cx| timeline::fit_selection(cx)).needs(clips, A_CLIP),
        command("timeline.taller", "Taller tracks", "Timeline", "row-height", |_, cx| timeline::scale_tracks(cx, 1.25)).in_film(),
        command("timeline.lower", "Lower tracks", "Timeline", "row-height", |_, cx| timeline::scale_tracks(cx, 0.8)).in_film(),
        command("timeline.new_sequence", "New sequence", "Timeline", "timeline", |w, cx| files::new_sequence(w, cx)).in_film(),
        on("timeline.snap", "Snapping", "Timeline", "magnet", toggles!(snapping)),
        on("timeline.link", "Linked selection", "Timeline", "link", toggles!(linking)),
        on("timeline.follow", "Follow the playhead", "Timeline", "arrow-bar-right", toggles!(follow)),
        on("timeline.thumbnails", "Pictures on clips", "Timeline", "photo", toggles!(thumbnails)),
        on("timeline.waveforms", "Sound on clips", "Timeline", "wave", toggles!(waveforms)),
        command("group.fold", "Fold the group", "Timeline", "chevron-right", |_, cx| groups(cx, false, false)).in_film(),
        command("group.open", "Open the group", "Timeline", "chevron-down", |_, cx| groups(cx, true, false)).in_film(),
        command("group.fold_all", "Fold all groups", "Timeline", "chevrons-right", |_, cx| groups(cx, false, true)).in_film(),
        command("group.open_all", "Open all groups", "Timeline", "chevron-down", |_, cx| groups(cx, true, true)).in_film(),
        command("timeline.add_captions", "Add a caption track", "Timeline", "captions", |_, cx| track(cx, TrackRole::Caption)).in_film(),
        command("timeline.add_title", "Add a title track", "Timeline", "typography", |_, cx| track(cx, TrackRole::Title)).in_film(),
        command("timeline.add_look", "Add a look track", "Timeline", "color-swatch", |_, cx| track(cx, TrackRole::Look)).in_film(),
        command("timeline.add_video", "Add a picture track", "Timeline", "video-plus", |_, cx| track(cx, TrackRole::Picture)).in_film(),
        command("timeline.add_voice", "Add a voice track", "Timeline", "microphone", |_, cx| track(cx, TrackRole::Voice)).in_film(),
        command("timeline.add_music", "Add a music track", "Timeline", "music", |_, cx| track(cx, TrackRole::Music)).in_film(),
        command("timeline.add_audio", "Add a sound track", "Timeline", "music-plus", |_, cx| track(cx, TrackRole::Sound)).in_film(),
        //
        command("view.fit_picture", "Fit the picture", "View", "arrows-minimize", |_, cx| monitor::zoom_to(cx, None)).in_film(),
        command("view.full_picture", "Picture at 100 %", "View", "photo", |_, cx| monitor::zoom_to(cx, Some(1.))).in_film(),
        command("view.fullscreen", "Full screen", "View", "fullscreen", |w, cx| window::toggle_cinema(w, cx)).in_film(),
        command("view.maximise", "Large picture", "View", "arrows-maximize", |_, cx| with(cx, |s, cx| s.turn_large(cx)))
            .in_film()
            .checked(|cx| app(cx).read(cx).frame.large.is_some()),
        command("view.palette", "Do or find anything", "View", "command", |w, cx| palette::open(w, cx)),
        command("view.search_media", "Search", "View", "search", |w, cx| browser::focus_search(w, cx)).in_film(),
        lists!("footage", "list.footage", "Footage, the list", "photo-video", None),
        lists!("titles", "list.titles", "Titles, the list", "typography", None),
        lists!("effects", "list.effects", "Effects, the list", "effects", None),
        lists!("sound", "list.sound", "Sound, the list", "waveform", None),
        lists!("captions", "list.captions", "Captions, the list", "subtitles", None),
        lists!("looks", "list.looks", "Looks, the list", "color-swatch", None),
        lists!("notes", "list.notes", "Notes, the list", "flag", None),
        command("side.left", "Open or close the left side", "View", "layout-sidebar", |_, cx| with(cx, |s, cx| s.turn_side(true, cx)))
            .in_film()
            .checked(|cx| app(cx).read(cx).frame.left),
        command("side.right", "Open or close the right side", "View", "layout-sidebar-right", |w, cx| {
            with(cx, |s, cx| s.turn_side(false, cx));
            // Opened with its key it takes the keyboard, so that Tab goes on to its values.
            if app(cx).read(cx).frame.right && w.last_input_was_keyboard() {
                // The next frame draws the side, the one after it can find its values.
                w.on_next_frame(|w, _| {
                    w.on_next_frame(|w, cx| {
                        // The pin comes first and is seldom what the key was pressed for.
                        if crate::ui::enter_region("right", w, cx) {
                            crate::ui::step_focus(false, w, cx);
                        }
                    })
                });
            }
        })
            .in_film()
            .checked(|cx| app(cx).read(cx).frame.right),
        command("view.whole_film", "The whole film", "View", "layout-grid", |_, cx| {
            let a = app(cx).read(cx);
            // Scenes that are only planned are seen there as well.
            let planned = a.project.papers.as_ref().is_some_and(|p| p.sequence == a.project.active_sequence && !p.scenes.is_empty());
            if !a.frame.whole_film && a.sequence().scenes.is_empty() && !planned {
                // The way to scenes is the act of the message, where there is one.
                let ways = ["scene.propose", "scene.new"];
                match ways.into_iter().find(|id| look(id, cx).1) {
                    Some(id) => crate::ui::toast_with(Tone::Info, "This film has no scenes yet.", name(id, cx), move |w, cx| run(id, w, cx), cx),
                    None => toast(Tone::Info, "This film has no scenes yet.", cx),
                }
            } else if registry::whole_film(cx).is_none() {
                not_yet(cx, "This version cannot show the film by chapters and scenes.");
            } else {
                with(cx, |s, cx| s.turn_whole_film(cx));
            }
        })
        .in_film()
        .checked(|cx| app(cx).read(cx).frame.whole_film),
        on("view.safe_areas", "Safe area", "View", "focus", toggles!(safe_areas)),
        on("view.grid", "Grid over the picture", "View", "grid-lines", toggles!(grid)),
        command("view.theme", "Light or dark", "View", "sun", |w, cx| settings::flip_appearance(w, cx)),
        //
        command("ai.hand", "Hand over, or take back", "AI", "hand", |w, cx| crate::asks::control::hand(w, cx)).in_film(),
        command("ai.pause", "Pause or resume the AI", "AI", "player-pause", |w, cx| crate::asks::control::pause(w, cx)).needs(ai_edits, "No AI edits the film"),
        command("ai.note", "Note at this frame", "AI", "flag", |w, cx| palette::note(w, cx)).in_film(),
        command("since.play", "Play what changed", "AI", "player-play", |w, cx| since::play(w, cx)).needs_so(|cx| editor(cx) && since::no_play(cx).is_none(), |cx| not_in_film(cx).or(since::no_play(cx)).unwrap_or_default()),
        command("since.keep", "Keep this change (Since)", "AI", "check", |w, cx| since::keep(w, cx)).needs_so(a_change, no_change),
        command("since.undo", "Undo this change (Since)", "AI", "arrow-back-up", |w, cx| since::undo(w, cx)).needs_so(a_change, no_change),
        command("since.ask", "Ask about this change (Since)", "AI", "help", |w, cx| since::ask(w, cx)).needs_so(a_change, no_change),
        //
        command("keys.previous", "Go to the keyframe before", "Movement", "chevron-left", |_, cx| with(cx, |s, cx| s.go_to_keyframe(false, cx))).needs(clips, A_CLIP),
        command("keys.next", "Go to the next keyframe", "Movement", "chevron-right", |_, cx| with(cx, |s, cx| s.go_to_keyframe(true, cx))).needs(clips, A_CLIP),
        //
        command("help.shortcuts", "Keys", "Help", "keyboard", |w, cx| settings::open(Some("shortcuts"), w, cx)),
        command("help.about", "About V-O-U-Y VIDEO", "Help", "info", |w, cx| settings::open(Some("about"), w, cx)),
    ];
    v.extend(cameras!(1 2 3 4 5 6 7 8 9));
    v
}

/// Says what is needed first. It goes by itself: nothing failed.
pub fn advise(text: impl Into<SharedString>, cx: &mut App) {
    toast(Tone::Info, text, cx);
}

/// Tells the user about something that did not work, in the corner of the window.
pub fn complain(text: impl Into<SharedString>, cx: &mut App) {
    toast(Tone::Bad, text, cx);
}

/// Reads the "Not used" columns of section 9 of the design. The tests of the whole program read them too.
#[cfg(test)]
#[path = "not_used.rs"]
mod not_used;

#[cfg(test)]
mod tests {
    use super::*;

    use super::not_used::{OTHER_SENSE, rows, word};

    const DESIGN: &str = include_str!("../../../docs/design.md");

    #[test]
    fn ids_are_unique_and_icons_exist() {
        let mut seen = std::collections::HashSet::new();
        for c in built_in() {
            assert!(seen.insert(c.id), "{} is there twice", c.id);
            assert!(!c.name.contains(['\u{2014}', '\u{2013}']) && !c.name.is_empty());
            assert!(c.icon.is_empty() || crate::assets::Assets::get(&format!("icons/{}.svg", c.icon)).is_some(), "{}: no icon called {}", c.id, c.icon);
        }
    }

    #[test]
    fn the_table_of_section_9_is_read() {
        let rows = rows(DESIGN);
        let of = |word: &str| rows.iter().find(|r| r.0.starts_with(word)).map(|r| r.1.clone()).unwrap_or_default();
        assert_eq!(of("Film"), ["Project", "movie"]);
        assert_eq!(of("Footage"), ["Media", "assets"], "clips (for files) holds for files only");
        assert_eq!(of("New empty film"), ["New project", "Empty film", "New film"]);
        assert_eq!(of("Mixes as"), ["Blend mode", "3D"]);
        assert!(rows.len() > 70, "{}", rows.len());
        for (word, place) in OTHER_SENSE {
            assert!(DESIGN.contains(place) && place.to_lowercase().contains(word), "the design no longer says: {place}");
        }
    }

    #[test]
    fn no_name_holds_a_word_the_design_does_not_use() {
        let rows = rows(DESIGN);
        assert_eq!(word("Import media", &rows).as_deref(), Some("Media"));
        assert_eq!(word("Show the whole timeline", &rows).as_deref(), Some("Show the whole timeline"));
        assert_eq!(word("Turn 3D on or off", &rows).as_deref(), Some("3D"));
        assert_eq!(word("Show motion presets", &rows).as_deref(), Some("Preset"));
        assert_eq!(word("New empty film", &rows), None, "the name of its own row");
        let names = built_in().into_iter().map(|c| (c.id, c.name)).chain(WORDS.iter().map(|w| (w.0, w.1)));
        for (id, name) in names {
            assert_eq!(word(name, &rows), None, "{id}: {name}");
        }
        let headings = built_in().into_iter().map(|c| c.group).chain(WORDS.iter().map(|w| w.2)).chain(HEADINGS.iter().map(|h| h.1));
        for heading in headings.filter(|h| !h.is_empty()) {
            assert_eq!(word(heading, &rows), None, "the heading {heading}");
        }
    }

    #[test]
    fn a_region_gets_the_name_and_the_heading_of_the_design() {
        let nothing: fn(&mut Window, &mut App) = |_, _| {};
        let all = listed([
            command("colour.bypass", "Bypass the grade", "Colour", "", nothing),
            command("inspector.key_scale", "Keyframe the scale", "Inspector", "", nothing),
            command("inspector.key_before", "Go to the previous keyframe", "Inspector", "", nothing),
            command("view.maximise", "Maximise the panel", "View", "", nothing),
            command("my.own", "My own", "Keyframes", "", nothing),
        ]);
        let of = |id: &str| all.iter().find(|c| c.id == id).map(|c| (c.name, c.group));
        assert_eq!(of("colour.bypass"), Some(("Before", "Colour")));
        assert_eq!(of("inspector.key_scale"), Some(("Keyframe the size", "Effects and settings")));
        assert_eq!(of("my.own"), Some(("My own", "Movement")));
        assert_eq!(of("inspector.key_before"), None, "one command with both keys (10.2)");
        assert_eq!((canonical("inspector.key_before"), canonical("keys.next")), ("keys.previous", "keys.next"));
        assert_eq!(of("view.maximise"), Some(("Large picture", "View")), "a command of this file stays");
        assert_eq!(all.len(), built_in().len() + 3);
        for (old, new) in ALIASES {
            assert!(built_in().iter().any(|c| c.id == *new) && !built_in().iter().any(|c| c.id == *old), "{old}");
        }
    }

    #[test]
    fn every_command_that_can_be_off_says_what_is_missing() {
        let all = built_in();
        for c in &all {
            assert!(!matches!(c.need, Need::Unsaid), "{} is off without a reason", c.id);
        }
        let said = all.iter().filter_map(|c| if let Need::Say(text) = c.need { Some((c.id, text)) } else { None });
        for (id, text) in said.chain(REASONS.iter().copied()) {
            assert!(!text.ends_with('.') && text.starts_with(char::is_uppercase), "{id}: {text}");
            // "Has" is no word for what an AI does to a part, and "A track" none for a part it gets (section 9). The film
            // has scenes, and a person selects a track.
            let other = word(text, &rows(DESIGN)).filter(|w| !["has", "a track"].contains(&w.to_lowercase().as_str()));
            assert!(!text.contains(['\u{2014}', '\u{2013}']) && other.is_none(), "{id}: {text}: {other:?}");
        }
        assert_eq!(listed_reason("keys.toggle"), Some(A_CLIP), "a whole id counts before its first part");
        assert_eq!(listed_reason("keys.hold"), Some(A_KEYFRAME));
        assert_eq!(listed_reason("my.own"), None);
        let nothing: fn(&mut Window, &mut App) = |_, _| {};
        assert!(command("my.own", "My own", "Clip", "", nothing).gives_reasons(), "it can always run");
        assert!(!command("my.own", "My own", "Clip", "", nothing).when(|_| false).gives_reasons());
        assert!(command("my.own", "My own", "Clip", "", nothing).needs(|_| false, "Wait for it").gives_reasons());
    }

    #[test]
    fn the_acts_of_an_ai_are_commands_already() {
        let all = built_in();
        for id in ["ai.hand", "ai.pause", "ai.note", "since.keep", "since.undo", "since.ask", "since.play"] {
            assert!(all.iter().any(|c| c.id == id && c.group == "AI"), "{id}");
        }
    }

    #[test]
    fn the_headings_are_those_the_menu_knows() {
        let mut headings: Vec<&str> = vec![];
        for c in built_in() {
            if !headings.contains(&c.group) {
                headings.push(c.group);
            }
        }
        assert_eq!(headings, ["File", "Edit", "Clip", "Mark", "Playback", "Tools", "Timeline", "View", "AI", "Movement", "Help", "Cameras"]);
    }
}
