//! One window: the open document, the panels around it and the commands that act on it.

use std::collections::{HashMap, HashSet};

use gpui::{
    Bounds, Context, CursorStyle, Entity, FocusHandle, Focusable, MouseButton, Pixels, Point, ScrollHandle, Subscription, UniformListScrollHandle, Window,
    prelude::*,
};
use vouy_design_core::bridge::{OpenRequest, Project};
use vouy_design_core::canvas::{Feedback, Freehand, HitIndex, Pen, View};
use vouy_design_core::doc::{Color, NodeId, NodeKind, Vec2};
use vouy_design_core::ops::{Placement, takes_glass};
use vouy_design_core::prefs::Prefs;
use vouy_design_core::text_edit::TextEdit;
use vouy_design_core::{EditResult, Editor};

use crate::ai::Ai;
use crate::canvas::comments::Talk;
use crate::canvas::fine::{Precise, has_points};
use crate::canvas::tiles::Tiles;
use crate::canvas::{Cropping, Flight, Gesture, Shade, Stage};
use crate::commands::{Cmd, Tool};
use crate::documents::FileState;
use crate::extra::recreate::Source;
use crate::extra::{Extra, ExtraCmd};
use crate::modes::Mode;
use crate::motion::Motion;
use crate::overlays::dialogs::{Ask, Dialog, Then};
use crate::overlays::menus::Menu;
use crate::overlays::palette::Finder;
use crate::overlays::picker::Picker;
use crate::panels::Side;
use crate::panels::left::LeftTab;
use crate::panels::left::assets::Shelf;
use crate::panels::left::find::Seek;
use crate::panels::left::layers::{DropAt, LayerDrag};
use crate::panels::left::variables::Vars;
use crate::panels::right::design::effects::EffectList;
use crate::panels::right::design::glass::Samples;
use crate::panels::right::inspect::Inspect;
use crate::panels::right::prototype::Proto;
use crate::panels::right::{Key, RightTab, picture_of};
use crate::shell::dock::GROUPS;
use crate::shell::home::Recents;
use crate::site::Site;
use crate::theme::Theme;
use crate::ui::field::{Field, FieldEvent};
use crate::ui::{Pull, Step};

pub struct Toast {
    pub text: String,
    pub bad: bool,
    pub hint: bool,
    pub serial: u64,
}

impl Toast {
    /// A check mark is only for what was done.
    pub fn icon(&self) -> &'static str {
        match (self.bad, self.hint) {
            (true, _) => "alert",
            (_, true) => "info",
            _ => "check",
        }
    }
}

/// How far the parts that scroll are scrolled.
#[derive(Default)]
pub struct Scrolls {
    pub menu: (Option<Menu>, ScrollHandle),
    pub picker: ScrollHandle,
    pub panel: ScrollHandle,
    pub home: ScrollHandle,
    pub folders: ScrollHandle,
    pub shortcuts: ScrollHandle,
}

/// A menu and where it was asked for.
type OpenMenu = (Menu, Point<Pixels>);

pub struct Workspace {
    pub ed: Editor,
    pub focus: FocusHandle,
    /// The open menu, or the colour picker when there is no menu.
    pub over: FocusHandle,
    /// The open dialog.
    pub sheet: FocusHandle,
    /// The button that opened a menu with the keyboard. It gets the keyboard back.
    pub back: Option<FocusHandle>,
    /// The menu, and whether the picker, was open when the keyboard was last given.
    pub opened: (Option<Menu>, bool),
    /// The list of layers.
    pub tree: FocusHandle,
    pub scrolls: Scrolls,
    pub stage: Entity<Stage>,
    pub left: Entity<Side>,
    pub right: Entity<Side>,
    pub left_tab: LeftTab,
    pub right_tab: RightTab,
    pub mode: Mode,
    pub motion: Motion,
    pub extra: Extra,
    pub site: Site,
    pub ai: Ai,
    pub inspect: Inspect,
    /// Which panel a narrow window shows.
    pub front_left: bool,
    /// The start screen shows instead of the canvas.
    pub home: bool,
    pub recents: Recents,
    pub finder: Option<Finder>,
    /// What was run from the search in this window, the last one first.
    pub ran: Vec<Cmd>,
    pub shelf: Shelf,
    pub review: crate::panels::left::review::Review,
    /// For what happens after a drag, which knows no window.
    pub window: gpui::AnyWindowHandle,
    pub vars: Vars,
    pub seek: Seek,
    pub talk: Talk,
    /// The tool each group of the dock was used with last.
    pub last_tools: [usize; GROUPS.len()],
    /// The window draws its own round corners.
    pub rounded: bool,
    pub fullscreen: bool,
    pub tool: Tool,
    pub gesture: Option<Gesture>,
    /// The mouse button that began the gesture.
    pub held: MouseButton,
    pub precise: Precise,
    pub view: View,
    pub views: HashMap<NodeId, View>,
    pub area: Bounds<Pixels>,
    pub fit_pending: bool,
    pub flight: Option<Flight>,
    pub cursor_now: CursorStyle,
    /// The arrow for turning is shown.
    pub turning: bool,
    /// A slider, dial or number label that is dragged.
    pub pull: Option<Pull>,
    pub tiles: Tiles,
    pub rest: crate::memory::Rest,
    pub hits: Option<(u64, NodeId, HitIndex)>,
    pub hover: Option<NodeId>,
    pub feedback: Feedback,
    pub text: Option<TextEdit>,
    pub pen: Option<Pen>,
    pub freehand: Option<Freehand>,
    pub space: bool,
    pub fields: HashMap<Key, (Entity<Field>, Subscription)>,
    pub menu: Option<OpenMenu>,
    pub picker: Option<Picker>,
    pub dialog: Option<Dialog>,
    pub toast: Option<Toast>,
    pub prefs: Prefs,
    pub file: FileState,
    pub project: Option<Project>,
    pub task: Option<String>,
    pub open_layers: HashSet<NodeId>,
    pub renaming: Option<NodeId>,
    pub naming: bool,
    /// The style whose name is typed in its menu.
    pub naming_style: Option<String>,
    pub drop_at: Option<DropAt>,
    pub layer_drag: Option<LayerDrag>,
    pub pressed_layer: Option<NodeId>,
    pub layer_rows: Vec<NodeId>,
    pub revealed: Vec<NodeId>,
    pub layer_scroll: UniformListScrollHandle,
    /// The prototype plays instead of the canvas.
    pub preview: bool,
    pub proto: Proto,
    /// The command that the next keys are for, while the list of shortcuts is open.
    pub recording: Option<(crate::commands::Cmd, gpui::Subscription)>,
    pub linked_padding: bool,
    pub split_corners: bool,
    /// The list of changes of an instance is folded.
    pub changes_folded: bool,
    /// The property of a component that is open in the panel.
    pub open_property: Option<String>,
    pub split_sides: bool,
    pub effects: EffectList,
    pub samples: Samples,
    /// The layer whose picture is cropped on the canvas.
    pub crop: Option<Box<Cropping>>,
    pub shade: Option<Shade>,
    /// The field that is being typed into, once it changed the document.
    pub edited: Option<Key>,
    /// The field with input that was not applied yet, and the layers it was meant for.
    pub typed: Option<(Key, Vec<NodeId>)>,
    /// What the field showed before it changed the open text.
    pub style_before: Option<f32>,
    /// The control the menu belongs to, for the menu and place it was opened with.
    pub menu_under: Option<(OpenMenu, gpui::Bounds<Pixels>)>,
    /// The menu this mouse press closed, so that its button does not open it again.
    pub shut_menu: Option<Menu>,
    pub fonts: Option<Vec<String>>,
    pub palette: Option<(u64, Vec<Color>)>,
    pub thumb: Option<(String, std::sync::Arc<gpui::RenderImage>)>,
    pub after_save: Option<Then>,
    /// The dialog to return to after a path was typed.
    pub behind: Option<Dialog>,
    pub closing: bool,
    toasts: u64,
    _watches: [Subscription; 3],
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Workspace {
    pub fn new(request: OpenRequest, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let prefs = Prefs::load();
        let appearance = cx.observe_window_appearance(window, |this, _, cx| Theme::apply(this.prefs.theme, cx));
        let focus = cx.focus_handle();
        // A field that is no longer shown would keep the keyboard.
        let lost = cx.on_focus_lost(window, |this, window, cx| {
            let back = this.back.take().unwrap_or_else(|| this.focus.clone());
            window.focus(&back, cx);
        });
        let blur = cx.on_blur(&focus, window, |this, _, cx| {
            this.space = false;
            cx.notify();
        });
        let me = cx.entity();
        let mut this = Self {
            ed: blank(cx),
            focus,
            over: cx.focus_handle(),
            sheet: cx.focus_handle(),
            back: None,
            opened: Default::default(),
            tree: cx.focus_handle().tab_stop(true),
            scrolls: Scrolls::default(),
            stage: cx.new(|_| Stage::new(&me)),
            left: cx.new(|cx| Side::new(&me, true, cx)),
            right: cx.new(|cx| Side::new(&me, false, cx)),
            left_tab: LeftTab::default(),
            right_tab: RightTab::default(),
            mode: Mode::default(),
            motion: Motion::default(),
            extra: Extra::default(),
            site: Site::default(),
            ai: Ai::default(),
            inspect: Inspect::default(),
            front_left: false,
            home: false,
            recents: Recents::default(),
            finder: None,
            ran: Vec::new(),
            shelf: Shelf::default(),
            review: Default::default(),
            window: window.window_handle(),
            vars: Vars::default(),
            seek: Seek::default(),
            talk: Talk::default(),
            last_tools: [0; GROUPS.len()],
            rounded: false,
            fullscreen: false,
            tool: Tool::Select,
            gesture: None,
            held: MouseButton::Left,
            precise: Precise::default(),
            view: View::default(),
            views: HashMap::new(),
            area: Bounds::default(),
            fit_pending: true,
            flight: None,
            cursor_now: CursorStyle::Arrow,
            turning: false,
            pull: None,
            tiles: Tiles::new(),
            rest: Default::default(),
            hits: None,
            hover: None,
            feedback: Feedback::default(),
            text: None,
            pen: None,
            freehand: None,
            space: false,
            fields: HashMap::new(),
            menu: None,
            picker: None,
            dialog: None,
            toast: None,
            prefs,
            file: FileState::new(),
            project: request.project.clone().and_then(|root| Project::new(root).ok()),
            task: request.task.clone(),
            open_layers: HashSet::new(),
            renaming: None,
            naming: false,
            naming_style: None,
            drop_at: None,
            layer_drag: None,
            pressed_layer: None,
            layer_rows: Vec::new(),
            revealed: Vec::new(),
            layer_scroll: UniformListScrollHandle::new(),
            preview: false,
            proto: Proto::default(),
            recording: None,
            linked_padding: true,
            split_corners: false,
            changes_folded: false,
            open_property: None,
            split_sides: false,
            effects: EffectList::default(),
            samples: Samples::default(),
            crop: None,
            shade: None,
            edited: None,
            typed: None,
            style_before: None,
            menu_under: None,
            shut_menu: None,
            fonts: None,
            palette: None,
            thumb: None,
            after_save: None,
            behind: None,
            closing: false,
            toasts: 0,
            _watches: [appearance, lost, blur],
        };
        if let Some(path) = request.path {
            this.load(&path, cx);
        }
        this.watch(window, cx);
        window.on_window_should_close(cx, {
            let this = cx.weak_entity();
            move |window, cx| this.update(cx, |this, cx| this.may_close(window, cx)).unwrap_or(true)
        });
        this
    }

    pub fn say(&mut self, text: impl Into<String>, bad: bool, cx: &mut Context<Self>) {
        self.tell(text.into(), bad, false, cx);
    }

    /// Says why nothing happened, or what goes on.
    pub fn hint(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.tell(text.into(), false, true, cx);
    }

    fn tell(&mut self, text: String, bad: bool, hint: bool, cx: &mut Context<Self>) {
        self.toasts += 1;
        let serial = self.toasts;
        self.toast = Some(Toast { text, bad, hint, serial });
        let wait = std::time::Duration::from_secs(if bad { 8 } else { 4 });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| {
                if this.toast.as_ref().is_some_and(|t| t.serial == serial) {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Shows the reason when an edit was refused.
    pub fn check<T>(&mut self, result: EditResult<T>, cx: &mut Context<Self>) -> Option<T> {
        cx.notify();
        match result {
            Ok(value) => Some(value),
            Err(e) => {
                self.say(e.to_string(), true, cx);
                None
            }
        }
    }

    pub fn go_to_page(&mut self, page: NodeId, cx: &mut Context<Self>) {
        if page == self.ed.page() {
            return;
        }
        self.settle(cx);
        self.views.insert(self.ed.page(), self.view);
        let moved = self.ed.set_page(page);
        self.check(moved, cx);
        self.page_changed();
    }

    /// Picks up the view of the page the editor now shows.
    pub fn page_changed(&mut self) {
        self.hover = None;
        self.flight = None;
        match self.views.get(&self.ed.page()) {
            Some(view) => self.view = *view,
            None => self.fit_pending = true,
        }
    }

    /// Whether something would be lost without a save, also what is being typed right now.
    pub fn unsaved(&self) -> bool {
        self.ed.is_dirty() || (self.text.is_some() && self.ed.is_live())
    }

    /// Ends whatever is half done, so that a command starts from a committed document.
    pub fn settle(&mut self, cx: &mut Context<Self>) {
        self.finish_field(cx);
        self.settle_points();
        if matches!(self.gesture, Some(Gesture::Move { .. })) {
            self.mouse_up(cx);
        }
        self.gesture = None;
        self.feedback = Feedback::default();
        self.end_text(cx);
        self.end_pen(false, cx);
        self.ed.commit_live();
    }

    pub fn run(&mut self, cmd: Cmd, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_some() && !matches!(cmd, Cmd::Quit | Cmd::Close) {
            if cmd == Cmd::Escape {
                self.close_dialog(window, cx);
            } else if cmd == Cmd::Enter {
                self.confirm(window, cx);
            }
            return;
        }
        if cmd == Cmd::Escape && cx.has_active_drag() {
            cx.stop_active_drag(window);
            self.shelf.landing = None;
            self.redraw_canvas(cx);
            return;
        }
        if self.pull.is_some() {
            if cmd == Cmd::Escape {
                self.end_pull(Step::Cancel, cx);
            }
            return;
        }
        if self.finder.is_some() {
            self.close_finder(window, cx);
            if matches!(cmd, Cmd::Palette | Cmd::Escape) {
                return;
            }
        }
        if self.dropper_first(cmd, cx) {
            return;
        }
        // An open menu closes before anything else.
        if cmd == Cmd::Escape && self.menu.take().is_some() {
            cx.notify();
            return;
        }
        if self.home && !self.can(cmd) {
            return;
        }
        let view_only = matches!(cmd, Cmd::Escape | Cmd::ZoomIn | Cmd::ZoomOut | Cmd::ZoomFit | Cmd::ZoomActual | Cmd::ZoomSelection);
        if self.gesture.is_some() && !view_only {
            return;
        }
        let in_preview = matches!(
            cmd,
            Cmd::New
                | Cmd::Open
                | Cmd::Save
                | Cmd::SaveAs
                | Cmd::Close
                | Cmd::Quit
                | Cmd::Escape
                | Cmd::Preview
                | Cmd::Nudge(..)
                | Cmd::BigNudge(..)
                | Cmd::Shortcuts
                | Cmd::About
        );
        if self.preview && !in_preview {
            return;
        }
        self.menu = None;
        if self.motion_first(cmd, cx) || self.run_fine_first(cmd, cx) {
            return;
        }
        if !matches!(
            cmd,
            // Saving keeps an open text open.
            Cmd::Escape
                | Cmd::Save
                | Cmd::Undo
                | Cmd::Redo
                | Cmd::ZoomIn
                | Cmd::ZoomOut
                | Cmd::ZoomFit
                | Cmd::ZoomActual
                | Cmd::ZoomSelection
                | Cmd::Enter
                | Cmd::Delete
        ) && !matches!(cmd, Cmd::Fine(fine) if fine.keeps_text())
        {
            self.settle(cx);
        }
        if matches!(cmd, Cmd::ZoomIn | Cmd::ZoomOut | Cmd::ZoomFit | Cmd::ZoomActual | Cmd::ZoomSelection) {
            self.ai_let_go();
        }
        let ids = self.ed.editable_selection();
        let page = self.ed.page();
        cx.notify();
        match cmd {
            Cmd::New if self.home => self.start_blank(cx),
            Cmd::New => self.new_document(window, cx),
            Cmd::Open => self.ask_open(window, cx),
            Cmd::Save => {
                self.after_save = None;
                self.save(window, cx);
            }
            Cmd::SaveAs => {
                self.after_save = None;
                self.save_as(window, cx);
            }
            Cmd::Import => self.ask_import(window, cx),
            Cmd::ImportFolder => self.pick(Ask::FigmaFolder, window, cx),
            Cmd::Export => self.show_export(window, cx),
            Cmd::ExportAll => self.show_files(self.ed.export_jobs(None), true, cx),
            Cmd::ImportNotes => self.show_notes(cx),
            Cmd::Recover => self.show_recovery(cx),
            Cmd::Close => {
                if self.may_close(window, cx) {
                    window.remove_window();
                }
            }
            Cmd::Quit => crate::quit(cx),
            Cmd::Undo => {
                if let Some(text) = &mut self.text
                    && text.undo(&mut self.ed)
                {
                    return;
                }
                if let Some(pen) = &mut self.pen {
                    if !pen.undo_point() {
                        self.pen = None;
                    }
                    return;
                }
                let typing = self.text.as_ref().map(|t| t.id());
                self.settle(cx);
                if typing.is_some_and(|id| self.ed.doc.get(id).is_none()) {
                    return;
                }
                let done = self.ed.undo();
                self.check(done, cx);
                self.after_history(page);
            }
            Cmd::Redo => {
                if let Some(text) = &mut self.text
                    && text.redo(&mut self.ed)
                {
                    return;
                }
                self.settle(cx);
                let done = self.ed.redo();
                self.check(done, cx);
                self.after_history(page);
            }
            Cmd::Cut => {
                if self.copy(&ids, cx) {
                    let done = self.ed.delete(&ids);
                    self.check(done, cx);
                }
            }
            Cmd::Copy => {
                let ids = self.ed.top_selection();
                self.copy(&ids, cx);
            }
            Cmd::Paste => self.paste(None, cx),
            Cmd::Duplicate => {
                let done = self.ed.duplicate(&ids, Vec2::new(10., 10.));
                self.check(done, cx);
            }
            Cmd::Delete if self.delete_arrow(cx) => {}
            Cmd::Delete => {
                if let Some(pen) = &mut self.pen {
                    if !pen.undo_point() {
                        self.pen = None;
                    }
                    return;
                }
                let done = match ids.as_slice() {
                    // Its instances then show the closest variant that is left.
                    [one] if vouy_design_core::doc::variant_set(&self.ed.doc, *one).is_some() => self.ed.remove_variant(*one),
                    _ => self.ed.delete(&ids),
                };
                self.check(done, cx);
            }
            Cmd::SelectAll => {
                let parent = self.ed.selection().first().and_then(|id| self.ed.doc.get(*id)).and_then(|n| n.parent).unwrap_or(page);
                let all: Vec<NodeId> = self.ed.doc.get(parent).map(|p| p.children.clone()).unwrap_or_default();
                let all: Vec<NodeId> = all.into_iter().filter(|id| self.ed.is_shown(*id) && !self.ed.is_locked(*id)).collect();
                self.ed.select(all);
            }
            Cmd::Same(same) => self.select_same(same, cx),
            Cmd::SelectOthers => {
                self.ed.select_inverse();
            }
            Cmd::SelectParent => {
                self.ed.select_parent();
            }
            Cmd::Escape => self.step_out(window, cx),
            Cmd::Enter => self.step_in(cx),
            Cmd::Rename if self.ed.top_selection().len() > 1 => self.show_rename(window, cx),
            Cmd::Rename => {
                if let Some(id) = self.ed.selection().first().copied() {
                    self.start_rename(id, window, cx);
                }
            }
            Cmd::Group => {
                let done = self.ed.group(&ids);
                self.check(done, cx);
            }
            Cmd::Frame => {
                let done = self.ed.frame_around(&ids);
                self.check(done, cx);
            }
            Cmd::Ungroup => {
                let done = self.ed.ungroup(&ids);
                self.check(done, cx);
            }
            Cmd::AutoLayout => self.toggle_auto_layout(cx),
            Cmd::Order(to) => {
                let done = self.ed.reorder(&ids, to);
                self.check(done, cx);
            }
            Cmd::Show => {
                let ids = self.ed.top_selection();
                let shown = ids.iter().all(|id| self.ed.doc.get(*id).is_some_and(|n| n.visible));
                let done = self.ed.set_visible(&ids, !shown);
                self.check(done, cx);
            }
            Cmd::Lock => {
                let ids = self.ed.top_selection();
                let locked = ids.iter().all(|id| self.ed.doc.get(*id).is_some_and(|n| n.locked));
                let done = self.ed.set_locked(&ids, !locked);
                self.check(done, cx);
            }
            Cmd::Flip(axis) => {
                let done = self.ed.flip(&ids, axis);
                self.check(done, cx);
            }
            Cmd::Align(to) => {
                let done = self.ed.align(&ids, to);
                self.check(done, cx);
            }
            Cmd::Distribute(axis) => {
                let done = self.ed.distribute(&ids, axis);
                self.check(done, cx);
            }
            Cmd::Component => {
                let made = match ids.as_slice() {
                    [one] => self.ed.create_component(*one),
                    _ => self.ed.one_step(|ed| {
                        let frame = ed.frame_around(&ids)?;
                        ed.create_component(frame)
                    }),
                };
                self.check(made, cx);
            }
            Cmd::Instance => {
                if let Some(id) = ids.first().copied() {
                    let at = self.ed.bounds(id).map(|b| Vec2::new(b.x + b.w + 40., b.y)).unwrap_or_default();
                    let made = self.ed.create_instance(id, page, at);
                    self.check(made, cx);
                }
            }
            Cmd::Detach => {
                let done = self.ed.detach(&ids);
                self.check(done, cx);
            }
            Cmd::ResetInstance => {
                let done = self.ed.reset_instance(&ids);
                self.check(done, cx);
            }
            Cmd::CombineVariants => {
                let made = self.ed.combine_as_variants(&ids);
                self.check(made, cx);
            }
            Cmd::AddVariant => {
                if let Some(id) = ids.first().copied() {
                    let made = self.ed.add_variant(id);
                    self.check(made, cx);
                }
            }
            Cmd::MainComponent => self.go_to_main(cx),
            Cmd::PushChanges => {
                if let Some(id) = ids.first().copied() {
                    let done = self.ed.push_changes_to_main(id);
                    if self.check(done, cx).is_some() {
                        self.say("The main component has the changes now.", false, cx);
                    }
                }
            }
            Cmd::AddLibrary => self.ask_library(None, window, cx),
            Cmd::Boolean(op) => {
                let done = self.ed.boolean(&ids, op);
                self.check(done, cx);
            }
            Cmd::Flatten => {
                let done = self.ed.flatten(&ids);
                self.check(done, cx);
            }
            Cmd::Outline => {
                let done = self.ed.outline_stroke(&ids);
                self.check(done, cx);
            }
            Cmd::Offset(by) => {
                for id in ids {
                    let done = self.ed.offset_path(id, f32::from(by));
                    self.check(done, cx);
                }
            }
            Cmd::Corners(radius) => {
                for id in ids {
                    let done = self.ed.set_point_corners(id, &[], f32::from(radius));
                    self.check(done, cx);
                }
            }
            Cmd::Taper(profile) => {
                for id in ids {
                    let done = self.ed.width_profile(id, profile);
                    self.check(done, cx);
                }
            }
            Cmd::TraceImage => {
                if let Some(id) = ids.first().copied() {
                    let done = self.ed.trace_image(id, 0.5);
                    self.check(done, cx);
                }
            }
            Cmd::TextOnPath => {
                let is_text = |id: &NodeId| self.ed.doc.get(*id).is_some_and(|n| matches!(n.kind, NodeKind::Text(_)));
                let text = ids.iter().copied().find(is_text);
                let path = ids.iter().copied().find(|id| !is_text(id));
                match (ids.len(), text, path) {
                    (2, Some(text), Some(path)) => {
                        let done = self.ed.text_on_path(text, path, 0.);
                        self.check(done, cx);
                    }
                    _ => self.say("Select one text and one shape to follow.", false, cx),
                }
            }
            Cmd::MakeGlass => self.make_glass(cx),
            Cmd::MergeGlass => {
                let done = self.ed.merge_glass(&ids);
                self.check(done, cx);
            }
            Cmd::Crop => {
                if !self.end_crop() {
                    self.start_crop(cx);
                }
            }
            Cmd::Mask => {
                let made = self.ed.use_as_mask(&ids);
                self.check(made, cx);
            }
            Cmd::Unmask => {
                let done = self.ed.release_mask(&ids);
                self.check(done, cx);
            }
            Cmd::ZoomIn => self.step_zoom(true, cx),
            Cmd::ZoomOut => self.step_zoom(false, cx),
            Cmd::ZoomActual => self.zoom_to(1., cx),
            Cmd::ZoomFit => self.fly_to(self.ed.page_bounds(), cx),
            Cmd::ZoomSelection => self.fly_to(self.ed.selection_bounds().or_else(|| self.ed.page_bounds()), cx),
            Cmd::Panels => self.toggle_panels(cx),
            Cmd::LeftPanel => self.show_panel(true, !self.shows(true), cx),
            Cmd::RightPanel => self.show_panel(false, !self.shows(false), cx),
            Cmd::Tab(tab) => {
                self.left_tab = tab;
                self.show_panel(true, true, cx);
                self.enter_tab(tab, window, cx);
            }
            Cmd::Comments => self.talk.hidden = !self.talk.hidden,
            Cmd::Preview => self.toggle_preview(window, cx),
            Cmd::Mode(mode) => {
                self.set_mode(mode, cx);
                self.show_panel(false, true, cx);
            }
            Cmd::RightTab(tab) => {
                self.set_mode(Mode::Design, cx);
                self.right_tab = tab;
                self.show_panel(false, true, cx);
            }
            Cmd::CopyCode(code) => self.copy_code(code, cx),
            Cmd::CopyTokens(json) => self.copy_tokens(json, cx),
            Cmd::StartHere => self.toggle_flow(cx),
            Cmd::ExportWeb => self.show_web(window, cx),
            Cmd::ExportSite => self.ask_site_folder(window, cx),
            Cmd::PreviewSite => self.preview_site(cx),
            Cmd::ExportGif => self.show_gif(cx),
            Cmd::Snap => {
                self.prefs.snap = !self.prefs.snap;
                self.save_prefs(cx);
            }
            Cmd::PixelGrid => {
                self.prefs.grid = !self.prefs.grid;
                self.save_prefs(cx);
            }
            Cmd::SelectionBar => {
                self.prefs.selection_bar = !self.prefs.selection_bar;
                self.save_prefs(cx);
            }
            Cmd::Theme(choice) => {
                self.prefs.theme = choice;
                self.save_prefs(cx);
                Theme::apply(choice, cx);
            }
            Cmd::Palette => self.open_finder(window, cx),
            Cmd::Shortcuts => self.dialog = Some(Dialog::Shortcuts),
            Cmd::About => self.dialog = Some(Dialog::About),
            Cmd::Pick(tool) => self.pick_tool(tool),
            Cmd::Fine(fine) => self.run_fine(fine, &ids, cx),
            Cmd::Motion(crate::motion::MotionCmd::Video) => self.export_video(window, cx),
            Cmd::Motion(motion) => self.run_motion(motion, cx),
            Cmd::Ai(ai) => self.run_ai(ai, window, cx),
            Cmd::Extra(extra) => self.run_extra(extra, &ids, window, cx),
            Cmd::Nudge(x, y) => self.nudge(&ids, x as f32, y as f32, cx),
            Cmd::BigNudge(x, y) => self.nudge(&ids, x as f32 * 10., y as f32 * 10., cx),
        }
    }

    /// Whether a command has something to act on now. Menus and the command palette ask this.
    pub fn can(&self, cmd: Cmd) -> bool {
        if self.home {
            return matches!(
                cmd,
                Cmd::Extra(ExtraCmd::Recreate(Source::File | Source::Clipboard))
                    | Cmd::New
                    | Cmd::Open
                    | Cmd::Recover
                    | Cmd::Close
                    | Cmd::Quit
                    | Cmd::Palette
                    | Cmd::Shortcuts
                    | Cmd::About
                    | Cmd::Theme(_)
                    | Cmd::Ai(crate::commands::AiCmd::Bar)
            );
        }
        let ids = self.ed.editable_selection();
        let kinds = |f: fn(&NodeKind) -> bool| ids.iter().filter_map(|id| self.ed.doc.get(*id)).any(|n| f(&n.kind));
        match cmd {
            Cmd::Undo => self.ed.can_undo() || self.text.is_some(),
            Cmd::Redo => self.ed.can_redo() || self.text.is_some(),
            Cmd::Cut | Cmd::Duplicate | Cmd::Delete | Cmd::Group | Cmd::Frame | Cmd::AutoLayout | Cmd::Order(_) | Cmd::Flip(_) | Cmd::Component => {
                !ids.is_empty()
            }
            Cmd::Flatten | Cmd::Outline | Cmd::Mask => !ids.is_empty(),
            Cmd::MakeGlass => ids.iter().filter_map(|id| self.ed.doc.get(*id)).any(takes_glass),
            Cmd::MergeGlass => {
                ids.len() > 1 && ids.iter().all(|id| self.ed.doc.get(*id).is_some_and(|n| takes_glass(n) && !matches!(n.kind, NodeKind::Text(_))))
            }
            Cmd::Crop => {
                matches!(ids[..], [id] if self.ed.doc.get(id).is_some_and(|n| picture_of(n).is_some() && !matches!(n.kind, NodeKind::Text(_))))
            }
            Cmd::Unmask => !self.ed.masks_in(&ids).is_empty(),
            Cmd::CopyTokens(_) => !self.ed.doc.variables.is_empty(),
            Cmd::ImportNotes => self.file.notes.is_some(),
            Cmd::Copy | Cmd::CopyCode(_) | Cmd::Show | Cmd::Lock | Cmd::Rename | Cmd::ZoomSelection | Cmd::Enter | Cmd::SelectParent => {
                !self.ed.selection().is_empty()
            }
            Cmd::Same(same) => self.can_match(same),
            Cmd::Ungroup => kinds(|k| matches!(k, NodeKind::Group | NodeKind::Frame(_) | NodeKind::BooleanOp(_))),
            Cmd::Align(_) => {
                let inside = |id: &NodeId| self.ed.doc.get(*id).and_then(|n| n.parent).is_some_and(|p| p != self.ed.page());
                ids.len() > 1 || ids.iter().any(inside)
            }
            Cmd::Distribute(_) => ids.len() > 2,
            Cmd::Boolean(_) => ids.len() > 1,
            Cmd::Instance | Cmd::AddVariant => ids.len() == 1 && kinds(|k| matches!(k, NodeKind::Component(_) | NodeKind::ComponentSet(_))),
            Cmd::CombineVariants => ids.len() > 1 && ids.iter().all(|id| self.can_be_variant(*id)),
            Cmd::MainComponent => matches!(self.ed.top_selection()[..], [id] if self.ed.main_component(id).is_ok_and(|m| m.page.is_some())),
            Cmd::PushChanges => matches!(ids[..], [id] if self.can_push(id)),
            Cmd::Detach | Cmd::ResetInstance => kinds(|k| matches!(k, NodeKind::Instance { .. })),
            Cmd::Nudge(..) | Cmd::BigNudge(..) => !ids.is_empty(),
            Cmd::Fine(fine) => self.can_fine(fine, &ids),
            Cmd::Motion(motion) => self.can_motion(motion),
            Cmd::Ai(ai) => self.can_ai(ai),
            Cmd::Extra(extra) => self.can_extra(extra, &ids),
            Cmd::StartHere => self.lone_screen().is_some(),
            Cmd::ExportWeb => !self.frames().is_empty(),
            Cmd::ExportSite | Cmd::PreviewSite => !vouy_design_core::site::pages(&self.ed.doc).is_empty(),
            Cmd::ExportGif => self.gif_link().is_some(),
            _ => true,
        }
    }

    /// Whether a command that switches something is on.
    pub fn is_on(&self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::Snap => self.prefs.snap,
            Cmd::PixelGrid => self.prefs.grid,
            Cmd::Comments => !self.talk.hidden,
            Cmd::Ai(crate::commands::AiCmd::Bar) => self.ai.open || self.chat_beside(),
            Cmd::Ai(crate::commands::AiCmd::Side) => self.prefs.ai.side,
            Cmd::Tab(tab) => self.shows(true) && self.left_tab == tab,
            Cmd::SelectionBar => self.prefs.selection_bar,
            Cmd::Panels => !self.prefs.left_hidden || !self.prefs.right_hidden,
            Cmd::LeftPanel => self.shows(true),
            Cmd::RightPanel => self.shows(false),
            Cmd::Theme(choice) => self.prefs.theme == choice,
            Cmd::Pick(tool) => self.tool == tool,
            Cmd::Fine(fine) => self.fine_on(fine),
            Cmd::Motion(motion) => motion == crate::motion::MotionCmd::Record && self.motion.record,
            Cmd::Extra(ExtraCmd::See(vision)) => self.extra.vision == vision,
            Cmd::Extra(ExtraCmd::Original) => self.over_now().is_some(),
            Cmd::StartHere => self.lone_screen().is_some_and(|id| self.ed.doc.flows.iter().any(|f| f.start == id)),
            _ => false,
        }
    }

    fn nudge(&mut self, ids: &[NodeId], x: f32, y: f32, cx: &mut Context<Self>) {
        if self.preview {
            return;
        }
        if self.crop_nudge(x, y) {
            return;
        }
        let done = self.ed.nudge(ids, x, y);
        self.check(done, cx);
    }

    /// The document was replaced by agents, which leave names that are typed and points alone where they can.
    pub fn after_help(&mut self, page: NodeId) {
        if page != self.ed.page() {
            self.views.insert(page, self.view);
            self.page_changed();
        }
        self.renaming = self.renaming.filter(|id| self.ed.doc.get(*id).is_some());
        self.keep_points();
    }

    fn after_history(&mut self, page: NodeId) {
        if page != self.ed.page() {
            self.views.insert(page, self.view);
            self.page_changed();
        }
        self.renaming = None;
        self.keep_points();
    }

    fn step_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.take().is_some() || self.renaming.take().is_some() || self.close_talk(cx) {
        } else if let Some(gesture) = self.gesture.take() {
            self.cancel_gesture(gesture);
        } else if self.end_crop() {
        } else if self.text.is_some() {
            self.end_text(cx);
        } else if self.pen.is_some() {
            self.end_pen(false, cx);
        } else if self.preview {
            self.stop_presenting(cx);
        } else if self.proto.listening.take().is_some() || self.proto.arrow.take().is_some() {
        } else if self.tool != Tool::Select {
            self.tool = Tool::Select;
        } else if self.ai.open && self.ed.selection().is_empty() {
            self.ai_back(window, cx);
            cx.notify();
            return;
        } else {
            let parents: Vec<NodeId> = self.ed.top_selection().iter().filter_map(|id| self.ed.doc.get(*id)?.parent).filter(|p| *p != self.ed.page()).collect();
            self.ed.select(parents);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn step_in(&mut self, cx: &mut Context<Self>) {
        if self.end_crop() {
            return;
        }
        if self.pen.is_some() {
            self.end_pen(false, cx);
            return;
        }
        let ids = self.ed.top_selection();
        if let [id] = ids.as_slice()
            && self.ed.doc.get(*id).is_some_and(|n| matches!(n.kind, NodeKind::Text(_)))
        {
            if !self.ed.is_locked(*id) {
                self.start_text(*id, None, cx);
            }
            return;
        }
        if self.can(Cmd::Crop) && self.ed.doc.get(ids[0]).is_some_and(|n| n.children.is_empty()) {
            self.start_crop(cx);
            return;
        }
        if let [id] = ids.as_slice()
            && !self.ed.is_locked(*id)
            && self.ed.doc.get(*id).is_some_and(has_points)
        {
            self.enter_points(*id, cx);
            return;
        }
        self.ed.select_children();
    }

    pub fn toggle_auto_layout(&mut self, cx: &mut Context<Self>) {
        let ids = self.ed.editable_selection();
        let done = match ids.as_slice() {
            [] => return,
            [id] if self.ed.doc.get(*id).is_some_and(|n| n.kind.frame_props().is_some()) => {
                let on = self.ed.doc.get(*id).and_then(|n| n.kind.frame_props()).is_some_and(|f| f.auto_layout.is_some());
                self.ed.set_auto_layout(*id, (!on).then(Default::default))
            }
            _ => self.ed.wrap_in_auto_layout(&ids).map(|_| ()),
        };
        self.check(done, cx);
    }

    /// Applies one inspector geometry change to the selection.
    pub fn place(&mut self, placement: Placement, live: bool, cx: &mut Context<Self>) {
        let ids = self.ed.editable_selection();
        self.ed.preview(|doc, ed| {
            for id in &ids {
                vouy_design_core::ops::place_in(doc, ed, *id, &placement);
            }
        });
        if !live {
            self.ed.commit_live();
        }
        cx.notify();
    }

    pub fn save_prefs(&mut self, cx: &mut Context<Self>) {
        // Other windows may have added files meanwhile.
        let disk = Prefs::load();
        self.merge_library_paths(&disk);
        self.prefs.recent = disk.recent;
        (self.prefs.figma_keys, self.prefs.shortcuts, self.prefs.ai) = (disk.figma_keys, disk.shortcuts, disk.ai);
        self.write_prefs(cx);
    }

    /// Saves the settings after the shortcuts of this window were changed.
    pub fn save_prefs_as_they_are(&mut self, cx: &mut Context<Self>) {
        let disk = Prefs::load();
        self.merge_library_paths(&disk);
        self.prefs.recent = disk.recent;
        self.write_prefs(cx);
    }

    pub fn write_prefs(&mut self, cx: &mut Context<Self>) {
        crate::ui::keep(&mut self.prefs, cx);
        if let Err(e) = self.prefs.save() {
            self.say(format!("The settings could not be saved: {e}"), true, cx);
        }
    }

    /// The text field of `key`, made on first use. While it has no focus it follows the document.
    pub fn field(&mut self, key: Key, shown: &str, window: &mut Window, cx: &mut Context<Self>) -> Entity<Field> {
        let made = self.fields.entry(key).or_insert_with(|| {
            let field = cx.new(|cx| {
                let mut field = Field::new("", window, cx);
                if key == Key::AiText {
                    field = field.text_size(14.).rows(crate::ai::ROWS);
                }
                field.set_name(key.name());
                field
            });
            let watch = cx.subscribe_in(&field, window, move |this, field, event, window, cx| this.field_event(key, field.clone(), event, window, cx));
            (field, watch)
        });
        let field = made.0.clone();
        if !field.focus_handle(cx).is_focused(window) {
            field.update(cx, |f, cx| f.sync(shown, cx));
        }
        field
    }

    fn field_event(&mut self, key: Key, field: Entity<Field>, event: &FieldEvent, window: &mut Window, cx: &mut Context<Self>) {
        let text = field.read(cx).text().trim().to_string();
        match event {
            FieldEvent::Changed => {
                if !key.searches() {
                    self.typed = Some((key, self.ed.selection().to_vec()));
                }
                self.field_changed(key, &text, cx);
            }
            FieldEvent::Submit | FieldEvent::Step(_) | FieldEvent::Cancel if self.own_key(key, event, window, cx) => {}
            FieldEvent::Submit if key == Key::Path => self.path_typed(window, cx),
            FieldEvent::Submit if key == Key::Palette => self.run_found(window, cx),
            FieldEvent::Submit if key == Key::AssetSearch => self.place_first_found(cx),
            FieldEvent::Submit if key == Key::Part(crate::panels::right::PartKey::Find) => self.pick_first_component(window, cx),
            FieldEvent::Submit if key == Key::LayerSearch => {
                if let Some(id) = self.layer_rows.first().copied() {
                    self.settle(cx);
                    self.ed.select([id]);
                    let bounds = self.ed.selection_bounds();
                    self.fly_to(bounds, cx);
                }
            }
            FieldEvent::Submit => {
                self.leave_field(key, &text, cx);
                window.focus(&self.focus, cx);
            }
            FieldEvent::Blur => self.leave_field(key, &text, cx),
            FieldEvent::Cancel => {
                self.typed = None;
                if key == Key::Palette {
                    self.close_finder(window, cx);
                    return;
                }
                self.field_cancelled(key);
                self.fields.remove(&key);
                self.renaming = None;
                self.naming = false;
                if self.naming_style.take().is_some() {
                    self.menu = None;
                }
                if key == Key::Part(crate::panels::right::PartKey::Find) {
                    self.menu = None;
                }
                if self.dialog.as_ref().is_some_and(Dialog::has_fields) {
                    self.close_dialog(window, cx);
                }
                window.focus(&self.focus, cx);
            }
            FieldEvent::Step(by) if key == Key::Palette => self.move_found(*by),
            FieldEvent::Picture(picture) => self.ai_paste(picture.clone(), cx),
            FieldEvent::Files(files) => self.ai_attach(files.clone(), cx),
            FieldEvent::Step(by) => {
                self.typed = None;
                self.field_step(key, &text, *by, cx);
            }
        }
        cx.notify();
    }

    fn leave_field(&mut self, key: Key, text: &str, cx: &mut Context<Self>) {
        if key.searches() {
            return;
        }
        let typed = self.typed.take_if(|(k, _)| *k == key).is_some_and(|(_, ids)| ids == self.ed.selection());
        if typed || matches!(key, Key::DocName | Key::LayerName | Key::VarName | Key::VarValue | Key::StyleName) {
            self.field_done(key, text, cx);
        } else {
            self.edited = None;
            self.commit_field();
        }
    }

    /// Applies what is typed in a field that still has the keyboard.
    pub fn finish_field(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.typed.as_ref().map(|(key, _)| *key).filter(|key| !key.searches()) else { return };
        let Some(text) = self.fields.get(&key).map(|(field, _)| field.read(cx).text().trim().to_string()) else { return };
        self.leave_field(key, &text, cx);
    }

    pub fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let looked = matches!(self.dialog, Some(Dialog::Look(_)));
        self.dialog = self.behind.take();
        self.after_save = None;
        window.focus(&self.focus, cx);
        if looked {
            self.look_away(cx);
            self.ai_write(window, cx);
        }
        cx.notify();
    }
}

/// An empty document whose page fits the theme.
pub fn blank(cx: &gpui::App) -> Editor {
    let mut ed = Editor::blank("Untitled");
    let page = ed.page();
    if let Some(NodeKind::Page { background }) = ed.doc.get_mut(page).map(|n| &mut n.kind) {
        *background = Theme::backdrop(cx);
    }
    ed
}
