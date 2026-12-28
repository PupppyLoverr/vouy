//! The top bar (3.5): the mark, the film with its path and state, what stands in the centre, undo, redo, the one
//! menu and Export. It is also where the window is dragged.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{App, Bounds, Context, Decorations, FontWeight, IntoElement, MouseButton, MouseMoveEvent, Pixels, SharedString, Window, WindowControlArea, div, prelude::*, px};

use crate::frame::{self, Regions};
use crate::shell::Shell;
use crate::state::{Page, app};
use crate::theme::{R_BTN, Sizes, Theme};
use crate::ui::{Item, Look, Place, Reachable as _, button, command_button, command_item, h, icon, item, measure, menu_button, open_menu, submenu, tip};
use crate::window::{mark, quality_items, quit};
use crate::{commands, popovers};

/// The mark with the air after it.
const MARK: f32 = 17. + 12.;
/// A chevron of the path with its air.
const CHEVRON: f32 = 12. + 2. * 6.;
/// The state stands this far after the path.
const STATE_GAP: f32 = 12.;
const DOT: f32 = 6.;
/// The least a name that is cut keeps: a letter or two and the ellipsis.
const CUT: f32 = 28.;

/// How wide a text of `body` is, near enough to say what gives way.
pub fn wide(text: &str) -> f32 {
    (text.chars().count() as f32 * 7.4).ceil()
}

/// The widths of what the left of the top bar wants to show. A part that is not there is 0.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Parts {
    pub film: f32,
    /// ", Trailer" after the name of the film.
    pub sequence: f32,
    pub chapter: f32,
    /// The number of the scene. 0 in a film without scenes.
    pub number: f32,
    pub scene: f32,
    pub state: f32,
}

/// What the left of the top bar shows in the room it has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// The state as a word. Otherwise it is a dot with a tip.
    pub word: bool,
    pub chapter: bool,
    /// The room of the name of the scene, and of the name of the film.
    pub scene: f32,
    pub film: f32,
}

/// Gives way in the order of 3.4: the state word becomes a dot, the chapter leaves, the name of the scene is cut
/// (its number stays), then the name of the film is cut.
pub fn give_way(room: f32, p: Parts) -> Fit {
    let path = |chapter: bool, scene: f32| {
        if p.number == 0. {
            return 0.;
        }
        (if chapter && p.chapter > 0. { CHEVRON + p.chapter } else { 0. }) + CHEVRON + p.number + scene
    };
    let state = |word: bool| if p.state == 0. { 0. } else { STATE_GAP + if word { p.state } else { DOT } };
    let all = |word: bool, chapter: bool, scene: f32, film: f32| MARK + film + p.sequence + path(chapter, scene) + state(word);
    for (word, chapter) in [(true, true), (false, true), (false, false)] {
        if all(word, chapter, p.scene, p.film) <= room {
            return Fit { word, chapter, scene: p.scene, film: p.film };
        }
    }
    let least = p.scene.min(CUT);
    let without = all(false, false, 0., p.film);
    if without + least <= room {
        return Fit { word: false, chapter: false, scene: (room - without).min(p.scene), film: p.film };
    }
    let film = (room - all(false, false, least, 0.)).max(CUT).min(p.film);
    Fit { word: false, chapter: false, scene: least, film }
}

/// The state of the film in words (3.5). A film that was never written to a file is not saved, even with nothing in
/// it yet.
pub fn file_word(on_disk: bool, dirty: bool, saving: bool) -> &'static str {
    if saving {
        "Saving"
    } else if on_disk && !dirty {
        "Saved"
    } else {
        "Not saved"
    }
}

/// The groups of the one menu, each with the headings of the commands it takes. What no group names is a tool.
const MENU: [(&str, &[&str]); 8] = [
    ("File", &["File", "Export"]),
    ("Edit", &["Edit"]),
    ("Clip", &["Clip"]),
    ("Mark", &["Mark"]),
    ("View", &["View", "Playback", "Timeline", "Workspaces"]),
    ("Tools", &[]),
    ("AI", &["AI", "Assistant", "Connections", "Agents"]),
    ("Help", &["Help"]),
];
const TOOLS: usize = 5;

/// The group of the menu a command with this heading stands in.
pub fn menu_of(heading: &str) -> usize {
    MENU.iter().position(|m| m.1.contains(&heading)).unwrap_or(TOOLS)
}

/// The headings of each group of the menu, in the order they are met, the group's own first.
pub fn menu_groups<'a>(headings: impl Iterator<Item = &'a str>) -> Vec<Vec<&'a str>> {
    let mut groups = vec![vec![]; MENU.len()];
    for heading in headings {
        let list: &mut Vec<&str> = &mut groups[menu_of(heading)];
        if !list.contains(&heading) {
            list.push(heading);
        }
    }
    for (i, list) in groups.iter_mut().enumerate() {
        if let Some(own) = list.iter().position(|h| *h == MENU[i].0) {
            list[..=own].rotate_right(1);
        }
    }
    groups
}

/// The one menu with every command of the program (3.5).
pub fn menu(cx: &App) -> Vec<Item> {
    let all = commands::all(cx);
    let groups = menu_groups(all.iter().map(|c| c.group));
    let of = |heading: &str| -> Vec<Item> {
        let mut out = vec![];
        for c in all.iter().filter(|c| c.group == heading) {
            out.push(command_item(c.id, cx));
            if c.id == "file.open" {
                out.push(recent(cx));
            }
        }
        if heading == "Playback" {
            out.push(submenu("Picture quality", Some("gauge"), quality_items(cx)));
        }
        out
    };
    let groups = MENU.iter().zip(groups).map(|((name, _), headings)| {
        let mut items = vec![];
        for (i, heading) in headings.iter().enumerate() {
            if i == 0 && *heading == *name {
                items.extend(of(heading));
            } else {
                items.push(submenu(heading.to_string(), None, of(heading)));
            }
        }
        submenu(*name, None, items)
    });
    groups.collect()
}

fn recent(cx: &App) -> Item {
    let recent = app(cx).read(cx).session.recent();
    let items = recent.into_iter().take(12).map(|(path, name, _)| {
        let note = path.parent().map(crate::state::file_name).unwrap_or_default();
        item(name, move |window, cx| {
            let path = path.clone();
            crate::files::guard(window, cx, move |window, cx| crate::files::open_path(&path, window, cx));
        })
        .note(note)
        .into()
    });
    submenu("Open recent", Some("history"), items.collect())
}

/// Puts the same commands into the menu bar of macOS.
#[cfg(target_os = "macos")]
pub fn native_menus(cx: &mut App) {
    use gpui::{Menu, MenuItem};
    let all = commands::all(cx);
    let menus: Vec<Menu> = MENU
        .iter()
        .enumerate()
        .map(|(i, (name, _))| Menu::new(*name).items(all.iter().filter(|c| menu_of(c.group) == i).map(|c| MenuItem::action(c.name, commands::Do(c.id)))))
        .collect();
    cx.set_menus(menus);
}

impl Shell {
    /// Lets an empty part of the top bar move the window. A double click makes it as large as the screen, or
    /// restores it.
    fn handle_area(&self, d: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        let d = d.window_control_area(WindowControlArea::Drag);
        if cfg!(windows) {
            return d;
        }
        d.on_mouse_down(
            MouseButton::Left,
            cx.listener(|s, e: &gpui::MouseDownEvent, window, _| {
                if e.click_count == 2 {
                    if cfg!(target_os = "macos") { window.titlebar_double_click() } else { window.zoom_window() }
                } else {
                    s.grabbed = true;
                }
            }),
        )
        .on_mouse_up(MouseButton::Left, cx.listener(|s, _, _, _| s.grabbed = false))
        .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, window, _| {
            if e.pressed_button == Some(MouseButton::Left) && std::mem::take(&mut s.grabbed) {
                window.start_window_move();
            }
        }))
    }

    pub(crate) fn top_bar(&mut self, r: &Regions, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let state = app(cx);
        let s = state.read(cx);
        let editor = s.page == Page::Editor;
        let mac = cfg!(target_os = "macos");
        // Some systems draw a frame with buttons around the window themselves.
        let own_buttons = !mac && (cfg!(windows) || matches!(window.window_decorations(), Decorations::Client { .. }));
        let margin = f32::from(z.margin);

        let name = s.project.name.clone();
        let sequences = s.sequences();
        let open = sequences.iter().find(|q| q.2).map(|q| q.1.clone()).filter(|_| sequences.len() > 1);
        let scene = s.scene_now();
        // Work that the person asked for comes before light copies, which are made by themselves.
        let job = s.running_jobs().find(|j| !j.automatic).or_else(|| s.running_jobs().next());
        let job = job.map(|j| (if j.automatic && j.kind == "proxy" { "Light copies".to_string() } else { j.title.clone() }, (j.progress.clamp(0., 1.) * 100.).round() as i64));
        let (on_disk, dirty, copied, busy) = (s.path.is_some(), s.dirty, s.is_copied(), s.is_busy());
        let jobs = !s.jobs.is_empty();
        let word: SharedString = file_word(on_disk, dirty, busy).into();
        // Whether the film is saved is always said, also while something is made.
        let state_text = job.as_ref().map_or(word.to_string(), |(title, share)| format!("{word}. {title} {share} %"));
        let path = s.path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "Not saved as a file yet".into());
        let path = if copied { format!("{path}. A copy of your changes is kept in case something goes wrong.") } else { path };
        let (undo, redo) = (s.undo_label.clone(), s.redo_label.clone());
        let exporting = s.frame.tool.as_deref() == Some("export");
        // The whole film has a main action of its own (2.4).
        let quiet = s.frame.whole_film && crate::asks::settings::view(cx).is_none();
        let has_scenes = scene.is_some() && crate::registry::whole_film(cx).is_some();

        // The room of the left part ends where the centre begins, or the right part when the centre is empty.
        let ends = [self.centre_at.get(), self.right_at.get()].into_iter().map(|b| f32::from(b.left())).find(|x| *x > 0.).unwrap_or(r.top.w * 0.6);
        let start = if mac && !window.is_fullscreen() { 80. } else { margin };
        let parts = Parts {
            film: wide(&name),
            sequence: open.as_ref().map_or(0., |o| wide(o) + wide(", ")),
            chapter: scene.as_ref().and_then(|s| s.0.as_ref()).map_or(0., |c| wide(c)),
            number: scene.as_ref().map_or(0., |s| wide(&s.1.to_string()) + 6.),
            scene: scene.as_ref().map_or(0., |s| wide(&s.2)),
            state: if editor { wide(&state_text) } else { 0. },
        };
        let fit = give_way(ends - start - 16., parts);

        let chevron = || icon("chevron-right", 12., t.faint).flex_none().mx(px(6.));
        let film = z
            .body
            .on(div())
            .id("film")
            .occlude()
            .flex_none()
            .max_w(px(fit.film + 2.))
            .truncate()
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.text)
            .child(name)
            .role(gpui::Role::Button)
            .aria_label(format!("{}, {}", s.project.name, word))
            .reachable(&t)
            .tooltip(tip(path, None))
            .on_mouse_down(MouseButton::Right, |_, window, cx| crate::files::rename_project(window, cx))
            .on_click(move |_, window, cx| {
                if has_scenes {
                    commands::run(frame::WHOLE_FILM, window, cx)
                } else {
                    crate::files::rename_project(window, cx)
                }
            });
        let sequence = open.map(|open| {
            let at = Rc::new(Cell::new(Bounds::default()));
            z.body.on(div()).id("sequence").role(gpui::Role::Button).aria_label(format!("Sequence {open}")).reachable(&t).relative().occlude().flex_none().text_color(t.text).child(format!(", {open}")).child(measure(at.clone())).on_click(move |_, window, cx| {
                let items = app(cx).read(cx).sequences().into_iter().map(|(id, name, on)| item(name, move |_, cx| app(cx).update(cx, |s, cx| s.open_sequence(id, cx))).checked(on).into());
                open_menu(Place::Below(at.get()), items.collect(), window, cx);
            })
        });
        let path = scene.map(|(chapter, number, scene)| {
            h().flex_none()
                .when_some(chapter.filter(|_| fit.chapter), |d, chapter| {
                    d.child(chevron()).child(z.body.on(div()).id("chapter").role(gpui::Role::Button).reachable(&t).occlude().flex_none().text_color(t.dim).child(chapter).on_click(|_, window, cx| commands::run(frame::WHOLE_FILM, window, cx)))
                })
                .child(chevron())
                .child(z.body.number().on(div()).flex_none().pr(px(6.)).text_color(t.text).child(number.to_string()))
                .child(z.body.on(div()).max_w(px(fit.scene + 2.)).truncate().text_color(t.text).child(scene))
        });
        let at = Rc::new(Cell::new(Bounds::default()));
        let state_word = editor.then(|| {
            let d = h().id("state").role(gpui::Role::Status).aria_label(state_text.clone()).relative().occlude().flex_none().ml(px(STATE_GAP)).child(measure(at.clone()));
            let d = match (&job, fit.word) {
                (Some(_), true) => d.child(z.body.on(div()).text_color(t.faint).child(state_text.clone())),
                (None, true) => d.child(z.body.on(div()).text_color(t.faint).child(word.clone())),
                (_, false) => d.h(z.h_btn).child(div().size(px(DOT)).rounded_full().bg(t.faint)).tooltip(tip(state_text.clone(), None)),
            };
            d.when(jobs, |d| d.role(gpui::Role::Button).reachable(&t).on_click(move |_, window, cx| popovers::open_jobs(at.get(), window, cx)))
        });
        let left = h()
            .min_w_0()
            .when(mac && !window.is_fullscreen(), |d| d.pl(px(80. - margin)))
            .child(div().pr(px(12.)).child(mark(&t)))
            .when(!editor, |d| d.child(z.body.on(div()).font_weight(FontWeight::MEDIUM).text_color(t.text).child("V-O-U-Y VIDEO")))
            .when(editor, |d| d.child(film).children(sequence).children(path).children(state_word));

        let centre = editor.then(|| self.centre.clone()).flatten();
        let export = button("export", "Export").large().command("file.export").off(crate::commands::why("file.export", cx));
        let export = if exporting { export.look(Look::Soft).active(true) } else if quiet { export.look(Look::Soft) } else { export.primary() };
        let right = h()
            .relative()
            .flex_none()
            .gap(px(4.))
            .child(measure(self.right_at.clone()))
            .when(editor, |d| {
                d.child(command_button("edit.undo", cx).large().tip(undo.map_or("Undo".to_string(), |u| format!("Undo: {u}"))))
                    .child(command_button("edit.redo", cx).large().tip(redo.map_or("Redo".to_string(), |r| format!("Redo: {r}"))))
            })
            .when(!mac, |d| d.child(menu_button("menu").large().on_open(|at, window, cx| {
                open_menu(Place::BelowEnd(at), menu(cx), window, cx);
                crate::ui::name_top("Menu", cx);
            })))
            .when(editor, |d| d.child(div().pl(px(4.)).child(export)))
            .when(own_buttons, |d| d.child(window_buttons(&t, window)));

        self.handle_area(h(), cx)
            .key_context(crate::ui::region("top", ""))
            .absolute()
            .left_0()
            .top_0()
            .w(px(r.top.w))
            .h(px(r.top.h))
            .px(z.margin)
            .justify_between()
            .bg(t.stage)
            .child(left)
            .children(centre.map(|c| {
                div().absolute().inset_0().flex().items_center().justify_center().child(div().relative().occlude().h(z.h_switch).child(measure(self.centre_at.clone())).child(c))
            }))
            .child(right)
    }
}

/// Smaller, larger, close: after a gap of 12, each 28 wide.
fn window_buttons(t: &Theme, window: &Window) -> impl IntoElement {
    let t = *t;
    let button = |id: &'static str, name: &'static str, area: WindowControlArea| {
        let said = match area {
            WindowControlArea::Min => "Make the window small",
            WindowControlArea::Max => "Make the window large, or as it was",
            _ => "Close the window",
        };
        h().id(id).role(gpui::Role::Button).aria_label(said).occlude().window_control_area(area).w(px(28.)).h(px(28.)).justify_center().rounded(R_BTN).hover(move |s| s.bg(t.hover)).child(icon(name, 11., t.dim))
    };
    h().pl(px(12.))
        .child(button("win-min", "win-min", WindowControlArea::Min).on_click(|_, window, _| window.minimize_window()))
        .child(button("win-max", if window.is_maximized() { "copy" } else { "win-max" }, WindowControlArea::Max).on_click(|_, window, _| window.zoom_window()))
        .child(button("win-close", "win-close", WindowControlArea::Close).on_click(|_, window, cx| crate::files::guard(window, cx, |_, cx| quit(cx))))
}

/// Where the centre and the right part of the top bar were drawn last.
pub(crate) type Seen = Rc<Cell<Bounds<Pixels>>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_without_a_file_is_not_called_saved() {
        assert_eq!(file_word(false, false, false), "Not saved");
        assert_eq!(file_word(true, false, false), "Saved");
        assert_eq!((file_word(true, true, false), file_word(false, true, false)), ("Not saved", "Not saved"));
        assert_eq!(file_word(true, true, true), "Saving");
    }

    fn parts() -> Parts {
        Parts { film: 100., sequence: 0., chapter: 80., number: 14., scene: 120., state: 40. }
    }

    #[test]
    fn everything_shows_when_there_is_room() {
        assert_eq!(give_way(600., parts()), Fit { word: true, chapter: true, scene: 120., film: 100. });
    }

    #[test]
    fn the_top_bar_gives_way_in_the_order_of_the_design() {
        let p = parts();
        let all = MARK + 100. + (CHEVRON + 80.) + CHEVRON + 14. + 120. + STATE_GAP + 40.;
        assert_eq!(give_way(all, p).word, true);
        // First the state word becomes a dot.
        let dot = give_way(all - 1., p);
        assert_eq!((dot.word, dot.chapter, dot.scene, dot.film), (false, true, 120., 100.));
        // Then the chapter leaves.
        let no_chapter = give_way(all - 40. + DOT - 1., p);
        assert_eq!((no_chapter.chapter, no_chapter.scene, no_chapter.film), (false, 120., 100.));
        // Then the name of the scene is cut. Its number stays.
        let cut = give_way(all - 40. + DOT - (CHEVRON + 80.) - 50., p);
        assert_eq!((cut.chapter, cut.scene, cut.film), (false, 70., 100.));
        // Last the name of the film is cut.
        let least = give_way(MARK + 60. + CHEVRON + 14. + CUT + STATE_GAP + DOT, p);
        assert_eq!((least.scene, least.film), (CUT, 60.));
        assert_eq!(give_way(0., p).film, CUT);
    }

    #[test]
    fn a_film_without_scenes_has_no_path() {
        let p = Parts { film: 100., state: 40., ..Default::default() };
        assert_eq!(give_way(MARK + 100. + STATE_GAP + 40., p), Fit { word: true, chapter: true, scene: 0., film: 100. });
        assert_eq!(give_way(MARK + 100. + STATE_GAP + 39., p).word, false);
        assert_eq!(give_way(MARK + 50. + STATE_GAP + DOT, p).film, 50.);
    }

    #[test]
    fn every_command_has_its_group_in_the_menu() {
        assert_eq!(MENU.map(|m| m.0), ["File", "Edit", "Clip", "Mark", "View", "Tools", "AI", "Help"]);
        assert_eq!((menu_of("Export"), menu_of("Playback"), menu_of("Colour"), menu_of("Assistant"), menu_of("Help")), (0, 4, 5, 6, 7));
        let groups = menu_groups(["Timeline", "View", "Colour", "Tools", "Sound", "File", "View"].into_iter());
        assert_eq!(groups[4], ["View", "Timeline"], "a group's own commands come first");
        assert_eq!(groups[5], ["Tools", "Colour", "Sound"]);
        assert_eq!(groups[0], ["File"]);
        assert!(groups[1].is_empty());
    }
}
