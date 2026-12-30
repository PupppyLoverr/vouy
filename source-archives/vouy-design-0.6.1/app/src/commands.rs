//! Every command with its label and shortcut. Menus, key bindings, the command palette and the shortcut list all read this table.

use std::collections::BTreeMap;
use std::sync::RwLock;

use gpui::{Action, App, KeyBinding, KeyBindingContextPredicate};
use vouy_design_core::canvas::draw::Shape;
use vouy_design_core::doc::{BooleanOp, ListKind};
use vouy_design_core::ops::{Align, Axis, Code, Same, WidthProfile, ZMove};
use vouy_design_core::prefs::ThemeChoice;

use crate::canvas::fine::FineCmd;
use crate::canvas::points::Tool as Points;
use crate::extra::ExtraCmd;
use crate::extra::compare::CompareCmd;
use crate::extra::proposal::Answer;
use crate::extra::recreate::Source;
use crate::extra::vision::Vision;
use crate::modes::Mode;
use crate::motion::MotionCmd;
use crate::panels::left::LeftTab;
use crate::panels::right::RightTab;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool {
    Select,
    Hand,
    Scale,
    Draw(Shape),
    Pen,
    Pencil,
    Text,
    Comment,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    New,
    Open,
    Save,
    SaveAs,
    Import,
    ImportFolder,
    Export,
    ExportAll,
    ImportNotes,
    Recover,
    ExportWeb,
    ExportSite,
    PreviewSite,
    ExportGif,
    Close,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Duplicate,
    Delete,
    SelectAll,
    Same(Same),
    SelectOthers,
    SelectParent,
    Escape,
    Enter,
    Rename,
    Group,
    Frame,
    Ungroup,
    AutoLayout,
    Order(ZMove),
    Show,
    Lock,
    Flip(Axis),
    Align(Align),
    Distribute(Axis),
    Component,
    Instance,
    Detach,
    ResetInstance,
    CombineVariants,
    AddVariant,
    MainComponent,
    PushChanges,
    AddLibrary,
    Boolean(BooleanOp),
    Flatten,
    Outline,
    Offset(i8),
    Corners(u8),
    Taper(WidthProfile),
    TraceImage,
    TextOnPath,
    MakeGlass,
    MergeGlass,
    Crop,
    Mask,
    Unmask,
    ZoomIn,
    ZoomOut,
    ZoomActual,
    ZoomFit,
    ZoomSelection,
    Panels,
    LeftPanel,
    RightPanel,
    Tab(LeftTab),
    Comments,
    RightTab(RightTab),
    Mode(Mode),
    CopyCode(Code),
    /// The variables, as JSON or as CSS.
    CopyTokens(bool),
    Preview,
    StartHere,
    Snap,
    PixelGrid,
    SelectionBar,
    Theme(ThemeChoice),
    Palette,
    Shortcuts,
    About,
    Pick(Tool),
    Nudge(i8, i8),
    BigNudge(i8, i8),
    Fine(FineCmd),
    Motion(MotionCmd),
    Extra(ExtraCmd),
    Ai(AiCmd),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AiCmd {
    /// Shows the AI bar, or puts it away.
    Bar,
    /// Moves the chat between the canvas and its side.
    Side,
    New,
    Stop,
    Undo,
}

#[derive(Clone, PartialEq, Action)]
#[action(namespace = design, no_json)]
pub struct Run(pub Cmd);

/// Where a shortcut works: everywhere in the window, or only while the canvas has the focus.
#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Window,
    Canvas,
    /// While the points of a shape are open. These win over the keys of the canvas.
    Points,
}

/// The headings of the shortcut list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    File,
    Edit,
    Arrange,
    View,
    Tools,
    Points,
}

impl Kind {
    pub const ALL: [(Kind, &str); 6] = [
        (Kind::Tools, "Tools"),
        (Kind::File, "File"),
        (Kind::Edit, "Edit"),
        (Kind::View, "View"),
        (Kind::Arrange, "Arrange"),
        (Kind::Points, "Points of a shape"),
    ];
}

use Cmd::*;
use Scope::{Canvas as C, Points as P, Window as W};

/// `mod` stands for Cmd on macOS and Ctrl elsewhere. Later keys of the same command are extra bindings.
const TABLE: &[(Cmd, &str, Scope, &str)] = &[
    (New, "New design", W, "mod-n"),
    (Open, "Open", W, "mod-o"),
    (Save, "Save", W, "mod-s"),
    (SaveAs, "Save as", W, "mod-shift-s"),
    (Import, "Import SVG or image", W, "mod-shift-i"),
    (ImportFolder, "Import a folder of Figma files", W, ""),
    (Export, "Export", W, "mod-shift-e"),
    (ExportAll, "Export all", W, "mod-alt-e"),
    (ImportNotes, "Notes about the Figma file", W, ""),
    (Recover, "Recover unsaved work", W, ""),
    (ExportWeb, "Prototype as web page", W, ""),
    (ExportSite, "Export the website", W, ""),
    (PreviewSite, "Preview the website", W, "mod-alt-p"),
    (ExportGif, "Transition as GIF", W, ""),
    (Close, "Close window", W, "mod-w"),
    (Quit, "Quit", W, "mod-q"),
    (Undo, "Undo", W, "mod-z"),
    (Redo, "Redo", W, "mod-shift-z"),
    (Redo, "", W, "mod-y"),
    (Cut, "Cut", C, "mod-x"),
    (Copy, "Copy", C, "mod-c"),
    (Paste, "Paste", C, "mod-v"),
    (Duplicate, "Duplicate", C, "mod-d"),
    (Delete, "Delete", C, "delete"),
    (Delete, "", C, "backspace"),
    (SelectAll, "Select all", C, "mod-a"),
    (SelectOthers, "Select everything else", C, "mod-shift-a"),
    (SelectParent, "Select the parent", C, "shift-enter"),
    (Same(Same::Look), "Select what looks the same", C, "mod-alt-a"),
    (Same(Same::Fill), "Select the same fill", C, ""),
    (Same(Same::Stroke), "Select the same stroke", C, ""),
    (Same(Same::Effect), "Select the same effects", C, ""),
    (Same(Same::Font), "Select the same font", C, ""),
    (Same(Same::Style), "Select the same style", C, ""),
    (Same(Same::Component), "Select instances of this component", C, ""),
    (Same(Same::Kind), "Select the same kind of layer", C, ""),
    (Same(Same::Name), "Select the same name", C, ""),
    (Escape, "Step out", C, "escape"),
    (Enter, "Edit text or step in", C, "enter"),
    (Rename, "Rename", C, "f2"),
    (Rename, "", C, "mod-r"),
    (Group, "Group", C, "mod-g"),
    (Frame, "Frame selection", C, "mod-alt-g"),
    (Ungroup, "Ungroup", C, "mod-shift-g"),
    (AutoLayout, "Auto layout", C, "shift-a"),
    (Extra(ExtraCmd::Repeat), "Repeat grid", C, "mod-shift-d"),
    (Extra(ExtraCmd::FillData), "Fill with data", C, "mod-alt-d"),
    (Extra(ExtraCmd::Section), "Put into a section", C, "mod-alt-shift-g"),
    (Extra(ExtraCmd::Join), "Join with arrows", C, "shift-l"),
    (Extra(ExtraCmd::CutOut), "Remove plain background", C, ""),
    (Extra(ExtraCmd::Recreate(Source::File)), "Recreate a screenshot", W, ""),
    (Extra(ExtraCmd::Recreate(Source::Clipboard)), "Recreate the copied picture", W, ""),
    (Extra(ExtraCmd::Recreate(Source::Layer)), "Recreate this picture", C, ""),
    (Extra(ExtraCmd::Original), "Show or hide the original", W, ""),
    (Extra(ExtraCmd::AgentRequest), "Copy request for an agent", W, ""),
    (Extra(ExtraCmd::PickColor), "Pick a color from the canvas", C, "i"),
    (Extra(ExtraCmd::Versions), "Versions", W, "mod-alt-y"),
    (Extra(ExtraCmd::Plugins), "Plugins", W, ""),
    (Extra(ExtraCmd::Live), "Edit together", W, ""),
    (Extra(ExtraCmd::TokensIn), "Import tokens", W, ""),
    (Extra(ExtraCmd::TokensOut), "Export tokens", W, ""),
    (Extra(ExtraCmd::Proposal(Answer::Look)), "Look at the proposal", W, ""),
    (Extra(ExtraCmd::Proposal(Answer::Accept)), "Accept the proposal", W, ""),
    (Extra(ExtraCmd::Proposal(Answer::Reject)), "Reject the proposal", W, ""),
    (Extra(ExtraCmd::Compare(CompareCmd::File)), "Compare with file", W, ""),
    (Extra(ExtraCmd::Compare(CompareCmd::Version)), "Compare with version", W, ""),
    (Extra(ExtraCmd::Compare(CompareCmd::Last)), "Last comparison", W, ""),
    (Extra(ExtraCmd::Compare(CompareCmd::Merge)), "Merge from file", W, ""),
    (Extra(ExtraCmd::See(Vision::Full)), "See all colors", W, ""),
    (Extra(ExtraCmd::See(Vision::NoRed)), "See without red", W, ""),
    (Extra(ExtraCmd::See(Vision::NoGreen)), "See without green", W, ""),
    (Extra(ExtraCmd::See(Vision::NoBlue)), "See without blue", W, ""),
    (Extra(ExtraCmd::See(Vision::Gray)), "See in gray", W, ""),
    (Order(ZMove::Forward), "Bring forward", C, "mod-]"),
    (Order(ZMove::Backward), "Send backward", C, "mod-["),
    (Order(ZMove::Front), "Bring to front", C, "]"),
    (Order(ZMove::Back), "Send to back", C, "["),
    (Show, "Show or hide", C, "mod-shift-h"),
    (Lock, "Lock or unlock", C, "mod-shift-l"),
    (Flip(Axis::Horizontal), "Flip horizontal", C, "shift-h"),
    (Flip(Axis::Vertical), "Flip vertical", C, "shift-v"),
    (Align(Align::Left), "Align left", C, "alt-a"),
    (Align(Align::CenterX), "Align horizontal centers", C, "alt-h"),
    (Align(Align::Right), "Align right", C, "alt-d"),
    (Align(Align::Top), "Align top", C, "alt-w"),
    (Align(Align::CenterY), "Align vertical centers", C, "alt-v"),
    (Align(Align::Bottom), "Align bottom", C, "alt-s"),
    (Distribute(Axis::Horizontal), "Distribute horizontally", C, "alt-shift-h"),
    (Distribute(Axis::Vertical), "Distribute vertically", C, "alt-shift-v"),
    (Component, "Create component", C, "mod-alt-k"),
    (Instance, "Place an instance", C, ""),
    (Detach, "Detach instance", C, "mod-alt-b"),
    (ResetInstance, "Reset instance", C, ""),
    (CombineVariants, "Combine as variants", C, ""),
    (AddVariant, "Add a variant", C, ""),
    (MainComponent, "Go to the main component", C, "shift-m"),
    (PushChanges, "Push changes to the main component", C, ""),
    (AddLibrary, "Add a library file", W, ""),
    (Boolean(BooleanOp::Union), "Union", C, "mod-alt-u"),
    (Boolean(BooleanOp::Subtract), "Subtract", C, "mod-alt-s"),
    (Boolean(BooleanOp::Intersect), "Intersect", C, "mod-alt-i"),
    (Boolean(BooleanOp::Exclude), "Exclude", C, "mod-alt-x"),
    (Flatten, "Flatten", C, "mod-e"),
    (Outline, "Outline stroke", C, "mod-shift-o"),
    (Offset(8), "Offset path outward 8", C, ""),
    (Offset(-8), "Offset path inward 8", C, ""),
    (Corners(8), "Round all points 8", C, ""),
    (Corners(0), "Sharpen all points", C, ""),
    (Taper(WidthProfile::TaperEnd), "Taper stroke at the end", C, ""),
    (Taper(WidthProfile::TaperStart), "Taper stroke at the start", C, ""),
    (Taper(WidthProfile::TaperBoth), "Taper stroke at both ends", C, ""),
    (Taper(WidthProfile::Bulge), "Widen stroke in the middle", C, ""),
    (TraceImage, "Trace picture", C, ""),
    (TextOnPath, "Put text on path", C, ""),
    (MakeGlass, "Make glass", C, "alt-g"),
    (MergeGlass, "Merge glass", C, ""),
    (Crop, "Crop picture", C, "alt-c"),
    (Mask, "Use as mask", C, "mod-alt-m"),
    (Unmask, "Release mask", C, "mod-alt-shift-m"),
    (ZoomIn, "Zoom in", W, "mod-="),
    (ZoomIn, "", W, "mod-+"),
    (ZoomOut, "Zoom out", W, "mod--"),
    (ZoomActual, "Zoom to 100%", W, "mod-0"),
    (ZoomFit, "Zoom to fit", C, "shift-1"),
    (ZoomFit, "", C, "!"),
    (ZoomFit, "", W, "mod-1"),
    (ZoomSelection, "Zoom to selection", C, "shift-2"),
    (ZoomSelection, "", C, "@"),
    (ZoomSelection, "", W, "mod-2"),
    (Panels, "Show or hide panels", W, "mod-\\"),
    (LeftPanel, "Show or hide the left panel", W, "mod-alt-l"),
    (RightPanel, "Show or hide the right panel", W, "mod-alt-r"),
    (Tab(LeftTab::Layers), "Show the layers", W, "alt-1"),
    (Tab(LeftTab::Assets), "Show the assets", W, "alt-2"),
    (Tab(LeftTab::Variables), "Show the variables", W, "alt-3"),
    (Tab(LeftTab::Find), "Find and replace", W, "mod-f"),
    (Tab(LeftTab::Find), "", W, "alt-4"),
    (Tab(LeftTab::Comments), "Show the list of comments", W, "alt-5"),
    (Tab(LeftTab::Review), "Review the page", W, "alt-6"),
    (Comments, "Show or hide comments", C, "shift-c"),
    (Cmd::RightTab(RightTab::Design), "Show the design settings", W, "alt-8"),
    (Cmd::RightTab(RightTab::Prototype), "Show the prototype", W, "alt-9"),
    (Cmd::RightTab(RightTab::Inspect), "Inspect sizes and code", W, "alt-0"),
    (Cmd::Mode(Mode::Design), "Design", W, "mod-alt-1"),
    (Cmd::Mode(Mode::Animate), "Animate", W, "mod-alt-2"),
    (Cmd::Mode(Mode::Site), "Website", W, "mod-alt-3"),
    (Cmd::Motion(MotionCmd::Play), "Play or pause the animation", W, ""),
    (Cmd::Motion(MotionCmd::Record), "Record keyframes", W, ""),
    (Cmd::Motion(MotionCmd::Copy), "Copy the animation", W, ""),
    (Cmd::Motion(MotionCmd::Paste), "Paste the animation", W, ""),
    (Cmd::Motion(MotionCmd::Clear), "Remove the animation", W, ""),
    (Cmd::Motion(MotionCmd::Video), "Animation as video", W, ""),
    (CopyCode(Code::Css), "Copy as CSS", W, ""),
    (CopyCode(Code::Tailwind), "Copy as HTML with Tailwind", W, ""),
    (CopyCode(Code::Html), "Copy as HTML", W, ""),
    (CopyCode(Code::React), "Copy as React", W, ""),
    (CopyCode(Code::ReactTailwind), "Copy as React with Tailwind", W, ""),
    (CopyCode(Code::ReactKit), "Copy as React with components", W, ""),
    (CopyCode(Code::TailwindKit), "Copy as React and Tailwind with components", W, ""),
    (CopyCode(Code::SwiftUi), "Copy as SwiftUI", W, ""),
    (CopyTokens(false), "Copy the variables as CSS", W, ""),
    (CopyTokens(true), "Copy the variables as JSON", W, ""),
    (Preview, "Present", W, "mod-p"),
    (StartHere, "Starting point of a flow", W, ""),
    (Snap, "Snap to layers", W, "mod-shift-;"),
    (PixelGrid, "Pixel grid above 800%", W, "mod-'"),
    (SelectionBar, "Bar above the selection", W, ""),
    (Theme(ThemeChoice::System), "Theme of the system", W, ""),
    (Theme(ThemeChoice::Light), "Light theme", W, ""),
    (Theme(ThemeChoice::Dark), "Dark theme", W, ""),
    (Palette, "Search everything", W, "mod-k"),
    (Shortcuts, "Keyboard shortcuts", W, "mod-/"),
    (About, "About vo.uy Design", W, ""),
    (Ai(AiCmd::Bar), "Design with AI", W, "mod-l"),
    (Ai(AiCmd::Side), "Move the AI chat to the side or back", W, "mod-shift-b"),
    (Ai(AiCmd::New), "New AI chat", W, ""),
    (Ai(AiCmd::Stop), "Stop the AI agents", W, ""),
    (Ai(AiCmd::Undo), "Undo the last AI request", W, ""),
    (Pick(Tool::Select), "Select", C, "v"),
    (Pick(Tool::Hand), "Hand", C, "h"),
    (Pick(Tool::Scale), "Scale", C, "k"),
    (Pick(Tool::Draw(Shape::Frame)), "Frame", C, "f"),
    (Pick(Tool::Draw(Shape::Rectangle)), "Rectangle", C, "r"),
    (Pick(Tool::Draw(Shape::Ellipse)), "Ellipse", C, "o"),
    (Pick(Tool::Draw(Shape::Line)), "Line", C, "l"),
    (Pick(Tool::Draw(Shape::Polygon)), "Polygon", C, "shift-p"),
    (Pick(Tool::Draw(Shape::Star)), "Star", C, "shift-s"),
    (Pick(Tool::Pen), "Pen", C, "p"),
    (Pick(Tool::Pencil), "Pencil", C, "b"),
    (Pick(Tool::Text), "Text", C, "t"),
    (Pick(Tool::Comment), "Comment", C, "c"),
    (Nudge(-1, 0), "", C, "left"),
    (Nudge(1, 0), "", C, "right"),
    (Nudge(0, -1), "", C, "up"),
    (Nudge(0, 1), "", C, "down"),
    (BigNudge(-1, 0), "", C, "shift-left"),
    (BigNudge(1, 0), "", C, "shift-right"),
    (BigNudge(0, -1), "", C, "shift-up"),
    (BigNudge(0, 1), "", C, "shift-down"),
    (Fine(FineCmd::EditPoints), "Edit points", C, ""),
    (Fine(FineCmd::OutlineText), "Turn text into shapes", C, ""),
    (Fine(FineCmd::Tidy), "Tidy up", C, "mod-alt-shift-t"),
    (Fine(FineCmd::Swap), "Swap two layers", C, ""),
    (Fine(FineCmd::Round), "Round to pixels", C, ""),
    (Fine(FineCmd::CopyLook), "Copy properties", C, "mod-alt-c"),
    (Fine(FineCmd::PasteLook), "Paste properties", C, "mod-alt-v"),
    (Fine(FineCmd::PasteReplace), "Paste to replace", C, "mod-shift-r"),
    (Fine(FineCmd::PasteOver), "Paste over selection", C, "mod-shift-v"),
    (Fine(FineCmd::List(Some(ListKind::Bullet))), "Bulleted list", W, "mod-shift-8"),
    (Fine(FineCmd::List(Some(ListKind::Bullet))), "", W, "mod-*"),
    (Fine(FineCmd::List(Some(ListKind::Numbered))), "Numbered list", W, "mod-shift-7"),
    (Fine(FineCmd::List(Some(ListKind::Numbered))), "", W, "mod-&"),
    (Fine(FineCmd::Rulers), "Rulers", C, "shift-r"),
    (Fine(FineCmd::Guides), "Guides", C, "mod-;"),
    (Fine(FineCmd::ClearGuides), "Remove all guides", C, ""),
    (Fine(FineCmd::Grids), "Layout grids", C, "shift-g"),
    (Fine(FineCmd::Point(Points::Move)), "Move points", P, "v"),
    (Fine(FineCmd::Point(Points::Pen)), "Add points", P, "p"),
    (Fine(FineCmd::Point(Points::Bend)), "Bend", P, "c"),
    (Fine(FineCmd::Point(Points::Cut)), "Cut a path", P, "x"),
    (Fine(FineCmd::Point(Points::Fill)), "Fill areas", P, "b"),
    (Fine(FineCmd::Smooth), "Smooth or sharp", P, "s"),
    (Fine(FineCmd::Join), "Join two points", P, "mod-j"),
    (Fine(FineCmd::ClosePath), "Close the path", P, "mod-shift-j"),
    (Fine(FineCmd::DeleteKeep), "Delete and keep the path", P, "shift-delete"),
    (Fine(FineCmd::DeleteKeep), "", P, "shift-backspace"),
    (Fine(FineCmd::Done), "Done with the points", P, "enter"),
];

/// Where Figma has other keys than the table. An empty spec takes a key away.
const FIGMA: &[(Cmd, &str)] = &[
    (Pick(Tool::Pencil), "shift-p"),
    (Pick(Tool::Draw(Shape::Polygon)), ""),
    (Pick(Tool::Draw(Shape::Star)), ""),
    (Import, "mod-shift-k"),
    (ZoomActual, "shift-0"),
    (Palette, "mod-/"),
    (Shortcuts, "ctrl-shift-?"),
];

/// Whether the Figma preset is on, and the keys chosen by hand by command name.
type Keymap = (bool, BTreeMap<String, String>);

static KEYMAP: RwLock<Keymap> = RwLock::new((false, BTreeMap::new()));

pub fn set_keymap(figma: bool, chosen: &BTreeMap<String, String>) {
    if let Ok(mut map) = KEYMAP.write() {
        *map = (figma, chosen.clone());
    }
}

fn keymap() -> Keymap {
    KEYMAP.read().map(|m| m.clone()).unwrap_or_default()
}

/// Every binding under a keymap: the command, where it works and its keys.
fn bound(map: &Keymap) -> Vec<(Cmd, Scope, String)> {
    let mut out = Vec::new();
    let mut done: Vec<Cmd> = Vec::new();
    for (cmd, label, scope, k) in TABLE {
        let chosen = map.1.get(cmd.label()).filter(|_| !cmd.label().is_empty()).map(String::as_str);
        let preset = FIGMA.iter().find(|(c, _)| map.0 && c == cmd).map(|(_, k)| *k);
        match chosen.or(preset) {
            // All keys of a command give way to the one that replaces them.
            Some(other) => {
                if !done.contains(cmd) && !label.is_empty() {
                    done.push(*cmd);
                    out.push((*cmd, *scope, other.to_string()));
                }
            }
            None => out.push((*cmd, *scope, k.to_string())),
        }
    }
    out.retain(|b| !b.2.is_empty());
    out
}

/// The commands that have these keys where `cmd` would get them.
pub fn holders(cmd: Cmd, spec: &str) -> Vec<Cmd> {
    let Some(scope) = TABLE.iter().find(|(c, ..)| *c == cmd).map(|t| t.2) else { return Vec::new() };
    // Keys of the whole window also reach the canvas, so those two cannot share.
    let meet = |other: Scope| other == scope || (other != P && scope != P);
    bound(&keymap()).into_iter().filter(|(c, s, k)| *c != cmd && k == spec && meet(*s) && !c.label().is_empty()).map(|b| b.0).collect()
}

fn keys(spec: &str) -> String {
    spec.replace("mod-", if cfg!(target_os = "macos") { "cmd-" } else { "ctrl-" })
}

pub fn bind_keys(cx: &mut App) {
    let bindings: Vec<KeyBinding> = bound(&keymap())
        .iter()
        .filter_map(|(cmd, scope, k)| {
            let context = KeyBindingContextPredicate::parse(match scope {
                C => "Canvas",
                P => "Points",
                W => "Workspace",
            })
            .ok()?;
            KeyBinding::load(&keys(k), Box::new(Run(*cmd)), Some(context.into()), false, None, cx).ok()
        })
        .collect();
    cx.bind_keys(bindings);
}

impl Cmd {
    pub fn label(self) -> &'static str {
        TABLE.iter().find(|(c, label, ..)| *c == self && !label.is_empty()).map(|(_, label, ..)| *label).unwrap_or_default()
    }

    pub fn hint(self) -> Option<String> {
        let spec = bound(&keymap()).into_iter().find(|(c, ..)| *c == self).map(|b| b.2)?;
        Some(pretty(&spec))
    }

    pub fn kind(self) -> Kind {
        match self {
            New
            | Open
            | Save
            | SaveAs
            | Import
            | ImportFolder
            | Export
            | ExportAll
            | ExportWeb
            | ExportSite
            | PreviewSite
            | ExportGif
            | Cmd::Motion(MotionCmd::Video)
            | ImportNotes
            | Recover
            | Extra(
                ExtraCmd::Versions
                | ExtraCmd::Plugins
                | ExtraCmd::Live
                | ExtraCmd::Recreate(_)
                | ExtraCmd::TokensIn
                | ExtraCmd::TokensOut
                | ExtraCmd::Proposal(_)
                | ExtraCmd::Compare(_),
            )
            | Close
            | Quit => Kind::File,
            Undo
            | Redo
            | Cut
            | Copy
            | Paste
            | Duplicate
            | Delete
            | SelectAll
            | Same(_)
            | SelectOthers
            | SelectParent
            | Escape
            | Enter
            | Rename
            | CopyCode(_)
            | CopyTokens(_)
            | Extra(ExtraCmd::AgentRequest)
            | Nudge(..)
            | BigNudge(..) => Kind::Edit,
            Pick(_) | Extra(ExtraCmd::PickColor) => Kind::Tools,
            Fine(cmd) => cmd.kind(),
            ZoomIn
            | ZoomOut
            | ZoomActual
            | ZoomFit
            | ZoomSelection
            | Panels
            | LeftPanel
            | RightPanel
            | Tab(_)
            | Cmd::RightTab(_)
            | Cmd::Mode(_)
            | Cmd::Motion(_)
            | Comments
            | Preview
            | StartHere
            | Snap
            | PixelGrid
            | SelectionBar
            | Theme(_)
            | Palette
            | Extra(ExtraCmd::See(_) | ExtraCmd::Original)
            | Shortcuts
            | About => Kind::View,
            _ => Kind::Arrange,
        }
    }
}

fn pretty(spec: &str) -> String {
    let mac = cfg!(target_os = "macos");
    let mut out = Vec::new();
    let mut rest = spec;
    for (name, on_mac, other) in [("mod-", "⌘", "Ctrl"), ("alt-", "⌥", "Alt"), ("shift-", "⇧", "Shift")] {
        if let Some(at) = rest.find(name).filter(|_| rest.len() > name.len()) {
            out.push(if mac { on_mac } else { other }.to_string());
            rest = if at == 0 { &rest[name.len()..] } else { rest };
        }
    }
    let key = rest.trim_start_matches("shift-").trim_start_matches("alt-");
    out.push(match key {
        "delete" => "Del".into(),
        "escape" => "Esc".into(),
        "enter" => "Enter".into(),
        k => k.to_uppercase(),
    });
    out.join(if mac { "" } else { "+" })
}

/// Every command with a label, in the order of the table.
pub fn listed() -> impl Iterator<Item = Cmd> {
    TABLE.iter().filter(|(_, label, ..)| !label.is_empty()).map(|(cmd, ..)| *cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_key_is_bound_twice_in_one_place() {
        for (i, (a, _, sa, ka)) in TABLE.iter().enumerate() {
            for (b, _, sb, kb) in &TABLE[i + 1..] {
                // Points take over keys of the canvas on purpose. Nothing else may hide a key.
                let apart = sa != sb && (*sa == P || *sb == P);
                assert!(ka.is_empty() || ka != kb || apart, "{a:?} and {b:?} share {ka}");
            }
        }
    }

    #[test]
    fn presets_and_own_keys_replace_the_table() {
        let of = |map: &Keymap, cmd| bound(map).into_iter().filter(|b| b.0 == cmd).map(|b| b.2).collect::<Vec<_>>();
        let plain = Keymap::default();
        assert_eq!(of(&plain, Redo), ["mod-shift-z", "mod-y"]);
        let figma = (true, BTreeMap::new());
        assert_eq!(of(&figma, Pick(Tool::Pencil)), ["shift-p"]);
        assert!(of(&figma, Pick(Tool::Draw(Shape::Polygon))).is_empty());
        let own = (false, BTreeMap::from([("Redo".to_string(), "mod-u".to_string()), ("Group".to_string(), String::new())]));
        assert_eq!(of(&own, Redo), ["mod-u"]);
        assert!(of(&own, Group).is_empty());
        for map in [plain, figma] {
            let all = bound(&map);
            for (i, a) in all.iter().enumerate() {
                for b in &all[i + 1..] {
                    let apart = a.1 != b.1 && (a.1 == P || b.1 == P);
                    assert!(a.2 != b.2 || apart, "{:?} and {:?} share {}", a.0, b.0, a.2);
                }
            }
        }
    }

    #[test]
    fn hints_read_well() {
        if !cfg!(target_os = "macos") {
            assert_eq!(pretty("mod-shift-z"), "Ctrl+Shift+Z");
            assert_eq!(pretty("mod--"), "Ctrl+-");
            assert_eq!(pretty("mod-alt-g"), "Ctrl+Alt+G");
            assert_eq!(pretty("alt-shift-h"), "Alt+Shift+H");
            assert_eq!(pretty("v"), "V");
        }
        assert_eq!(Cmd::Redo.label(), "Redo");
    }

    #[test]
    fn every_command_with_a_key_is_listed_once() {
        for (cmd, ..) in TABLE.iter().filter(|(cmd, ..)| !matches!(cmd, Nudge(..) | BigNudge(..))) {
            assert_eq!(listed().filter(|c| c == cmd).count(), 1, "{cmd:?}");
        }
    }
}
