//! The frame of the app: the header, the panels, the start screen and what folds.

use gpui::{Focusable, InputEvent};

use super::shell::{place, press_at};
use super::*;
use crate::commands::Cmd;
use crate::modes::Mode;
use crate::overlays::menus::Menu;
use crate::panels::right::Key;

/// Saves pictures of every surface in both themes and three sizes when `VOUY_DESIGN_SHOTS` names a folder. Needs a Vulkan driver.
#[test]
fn pictures_of_the_frame() {
    let Some(dir) = std::env::var_os("VOUY_DESIGN_SHOTS").map(|d| PathBuf::from(d).join("look")) else { return };
    let only = std::env::var("VOUY_DESIGN_ONLY").unwrap_or_default();
    home();
    std::fs::create_dir_all(&dir).unwrap();
    use vouy_design_core::prefs::ThemeChoice;
    type Setup = fn(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>);
    let shots: [(&str, Setup); 27] = [
        ("home", |this, _, cx| this.show_home(cx)),
        ("box", |this, _, _| {
            poster(this);
            let id = named(this, "Tablet");
            this.ed.select([id]);
        }),
        ("text", |this, _, _| {
            poster(this);
            let id = this.ed.doc.nodes.values().find(|n| matches!(&n.kind, NodeKind::Text(t) if t.content == "Evening walk")).unwrap().id;
            this.ed.select([id]);
        }),
        ("none", |this, _, _| {
            poster(this);
            this.ed.select([]);
        }),
        ("empty", |_, _, _| {}),
        ("hint", |this, _, _| this.pick_tool(crate::commands::Tool::Pen)),
        ("pages", |this, window, cx| {
            poster(this);
            this.ed.add_page(Some("Icons")).unwrap();
            this.ed.add_page(Some("Website")).unwrap();
            crate::ui::flip_more("Pages", window, cx);
        }),
        ("palette", |this, window, cx| {
            poster(this);
            this.open_finder(window, cx);
        }),
        ("menu", |this, _, _| {
            poster(this);
            this.menu = Some((Menu::Canvas(Vec2::new(100., 100.)), point(px(380.), px(90.))));
        }),
        ("app-menu", |this, _, _| {
            poster(this);
            this.menu = Some((Menu::App, point(px(20.), px(48.))));
        }),
        ("zoom-menu", |this, window, _| {
            poster(this);
            this.menu = Some((Menu::Zoom, point(window.viewport_size().width - px(220.), px(48.))));
        }),
        ("choice", |this, _, _| poster(this)),
        ("picker", |this, window, cx| {
            poster(this);
            this.open_picker(crate::overlays::picker::Target::Fill(0), point(window.viewport_size().width - px(280.), px(300.)), cx);
        }),
        ("export", |this, window, cx| {
            poster(this);
            this.show_export(window, cx);
        }),
        ("shortcuts", |this, window, cx| {
            poster(this);
            this.run(Cmd::Shortcuts, window, cx);
        }),
        ("animate", |this, window, cx| {
            poster(this);
            this.run(Cmd::Mode(crate::modes::Mode::Animate), window, cx);
        }),
        ("site", |this, window, cx| {
            poster(this);
            this.run(Cmd::Mode(crate::modes::Mode::Site), window, cx);
        }),
        ("assets", |this, window, cx| {
            poster(this);
            for name in ["Phone", "Pond", "Hill"] {
                let id = named(this, name);
                this.ed.create_component(id).unwrap();
            }
            this.run(Cmd::Tab(crate::panels::left::LeftTab::Assets), window, cx);
        }),
        ("find", |this, window, cx| {
            poster(this);
            this.run(Cmd::Tab(crate::panels::left::LeftTab::Find), window, cx);
        }),
        ("vars", |this, window, cx| {
            poster(this);
            this.run(Cmd::Tab(crate::panels::left::LeftTab::Variables), window, cx);
        }),
        ("comments", |this, window, cx| {
            poster(this);
            this.run(Cmd::Tab(crate::panels::left::LeftTab::Comments), window, cx);
        }),
        ("inspect", |this, window, cx| {
            poster(this);
            this.run(Cmd::RightTab(crate::panels::right::RightTab::Inspect), window, cx);
        }),
        ("points", |this, _, cx| {
            poster(this);
            let id = named(this, "Hill");
            this.ed.select([id]);
            this.enter_points(id, cx);
        }),
        ("more", |this, window, cx| {
            poster(this);
            let id = this.ed.doc.nodes.values().find(|n| matches!(&n.kind, NodeKind::Text(t) if t.content == "Evening walk")).unwrap().id;
            this.ed.select([id]);
            this.add_paint(true, cx);
            for name in ["Text", "Stroke", "Place"] {
                crate::ui::flip_more(name, window, cx);
            }
        }),
        ("long", |this, window, cx| {
            poster(this);
            this.ed.doc.name = "A very long name for a design that nobody would read to its end anyway".into();
            crate::ui::flip_more("Pages", window, cx);
        }),
        ("focus", |this, _, _| poster(this)),
        ("toast", |this, _, cx| {
            poster(this);
            this.say("Saved the design", false, cx);
        }),
    ];
    let mut cx = gpui::HeadlessAppContext::with_platform(
        std::sync::Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("fallback")),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(crate::start);
    recent_files();
    let sizes = [(1360., 900.), (1000., 700.), (760., 600.)];
    let themes = [("dark", ThemeChoice::Dark), ("light", ThemeChoice::Light)];
    let all = shots.iter().flat_map(|shot| sizes.into_iter().flat_map(move |size| themes.map(move |theme| (shot, size, theme))));
    for ((name, setup), (w, h), (tone, theme)) in all {
        let file = format!("{name}-{w}-{tone}");
        if !only.is_empty() && !only.split(',').any(|wanted| file.starts_with(wanted)) {
            continue;
        }
        let window = cx.open_window(size(px(w), px(h)), |window, cx| crate::build(OpenRequest::default(), window, cx)).unwrap();
        cx.run_until_parked();
        cx.update_window(window.into(), |view, window, cx| {
            view.downcast::<Workspace>().unwrap().update(cx, |this, cx| {
                crate::theme::Theme::apply(theme, cx);
                this.ed = crate::workspace::blank(cx);
                this.tiles.reset();
                this.prefs = vouy_design_core::prefs::Prefs { theme, recent: this.prefs.recent.clone(), ..Default::default() };
                setup(this, window, cx);
                this.fit_pending = true;
                cx.notify();
            });
        })
        .unwrap();
        for _ in 0..16 {
            std::thread::sleep(std::time::Duration::from_millis(12));
            cx.advance_clock(std::time::Duration::from_millis(40));
            cx.update_window(window.into(), |_, window, _| window.refresh()).unwrap();
            cx.run_until_parked();
        }
        if *name == "choice" {
            let position = point(px(w - 190.), px(319.));
            let (button, modifiers, click_count) = (MouseButton::Left, Modifiers::default(), 1);
            cx.update_window(window.into(), |_, window, cx| {
                window.dispatch_event(gpui::MouseDownEvent { button, position, modifiers, click_count, first_mouse: false }.to_platform_input(), cx);
                window.dispatch_event(gpui::MouseUpEvent { button, position, modifiers, click_count }.to_platform_input(), cx);
                window.refresh();
            })
            .unwrap();
            cx.run_until_parked();
            for _ in 0..8 {
                std::thread::sleep(std::time::Duration::from_millis(12));
                cx.advance_clock(std::time::Duration::from_millis(40));
                cx.update_window(window.into(), |_, window, _| window.refresh()).unwrap();
                cx.run_until_parked();
            }
        }
        if *name == "focus" {
            cx.update_window(window.into(), |view, window, cx| {
                view.downcast::<Workspace>().unwrap().update(cx, |this, cx| {
                    let field = this.fields[&Key::Num(crate::panels::right::Prop::W)].0.clone();
                    field.update(cx, |f, cx| f.edit(window, cx));
                });
                window.refresh();
            })
            .unwrap();
            cx.run_until_parked();
        }
        cx.capture_screenshot(window.into()).unwrap().save(dir.join(format!("{file}.png"))).unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            crate::ui::recall(&Default::default(), cx);
            window.remove_window()
        })
        .unwrap();
    }
}

fn names(view: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |this, _| this.finder.as_ref().unwrap().found.iter().take(5).map(|f| f.label.clone()).collect())
}

#[gpui::test]
fn the_modes_stay_in_the_middle_in_every_window(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    for width in [1360., 1000., 760., 640.] {
        cx.simulate_resize(size(px(width), px(700.)));
        cx.run_until_parked();
        let (first, last) = (place(cx, "mode-Design"), place(cx, "mode-Website"));
        let middle = f32::from(first.left() + last.right()) / 2.;
        assert!((middle - width / 2.).abs() < 1., "{width}: {middle}");
        press_at(cx, "mode-Website");
        view.read_with(cx, |this, _| assert_eq!(this.mode, Mode::Site));
        press_at(cx, "mode-Design");
        view.read_with(cx, |this, _| assert_eq!(this.mode, Mode::Design));
    }
}

#[gpui::test]
fn the_name_has_room_beside_a_wide_panel(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_resize(size(px(860.), px(700.)));
    view.update(cx, |this, cx| {
        this.ed.doc.name = "Evening walks for the family".into();
        this.prefs.left_width = 320.;
        cx.notify();
    });
    let (name, modes) = (place(cx, "doc-name"), place(cx, "mode-Design"));
    assert!(name.size.width > px(90.), "{name:?}");
    assert!(name.right() < modes.left(), "{name:?} {modes:?}");
}

#[gpui::test]
fn a_list_hangs_under_its_field_or_stands_above_it(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    rectangle(&view, cx, (100., 100.), (200., 200.));
    let field = place(cx, "choose-Blend");
    let mut seen = Vec::new();
    for part in [0.2, 0.8] {
        let p = point(field.left() + field.size.width * part, field.center().y);
        cx.simulate_click(p, Modifiers::default());
        let list = place(cx, "menu");
        assert!(list.top() >= field.bottom() && list.top() < field.bottom() + px(12.), "{list:?} {field:?}");
        assert!(list.size.width >= field.size.width - px(1.));
        seen.push(list.left());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
    }
    assert_eq!(seen[0], seen[1], "it opens at the same place wherever the field was hit");

    press_at(cx, "choose-Blend");
    cx.simulate_click(point(field.left() + px(230.), field.bottom() + px(330.)), Modifiers::default());
    view.read_with(cx, |this, _| assert!(this.menu.is_none()));
    press_at(cx, "choose-Blend");
    view.read_with(cx, |this, _| assert!(this.menu.is_some(), "one click opens it again"));
    cx.simulate_keystrokes("escape");

    let middle = f32::from(field.center().y);
    for high in [middle + 40., middle * 1.6] {
        cx.simulate_resize(size(px(1000.), px(high)));
        let field = place(cx, "choose-Blend");
        press_at(cx, "choose-Blend");
        let list = place(cx, "menu");
        assert!(list.top() >= px(0.) && list.bottom() <= px(high) && list.right() <= px(1000.), "{high}: {list:?}");
        assert!(list.top() >= field.bottom() || list.bottom() <= field.top(), "{high}: {list:?} covers {field:?}");
        cx.simulate_keystrokes("escape");
    }
}

#[gpui::test]
fn a_list_opened_with_the_keyboard_hangs_there_too(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    rectangle(&view, cx, (100., 100.), (200., 200.));
    let field = place(cx, "choose-Blend");
    // The number of the opacity and its variable stand before it.
    cx.simulate_click(point(field.right() + px(60.), field.top() - px(20.)), Modifiers::default());
    view.update_in(cx, |this, window, cx| window.focus(&this.fields[&Key::Num(crate::panels::right::Prop::Opacity)].0.focus_handle(cx), cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("tab tab");
    super::faults::enter(cx);
    let list = place(cx, "menu");
    view.read_with(cx, |this, _| assert_eq!(this.menu.unwrap().0, Menu::Choose(crate::panels::right::Choice::Blend)));
    assert!(list.top() >= field.bottom() && list.top() < field.bottom() + px(12.), "{list:?} {field:?}");
}

#[gpui::test]
fn the_ends_and_corners_of_a_stroke_fill_the_row(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    rectangle(&view, cx, (100., 100.), (200., 200.));
    press_at(cx, "add-stroke");
    press_at(cx, "more-Stroke");
    for icon in ["join-0", "join-2", "line-kind-0"] {
        assert!(place(cx, icon).size.width > px(50.), "{icon}");
    }
}

#[test]
fn times_of_an_animation_say_their_unit() {
    use crate::motion::Num;
    assert_eq!([Num::Start, Num::Duration, Num::Length].map(Num::unit), ["ms", "ms", "s"]);
}

#[gpui::test]
fn the_header_says_when_colors_are_changed(cx: &mut TestAppContext) {
    use crate::extra::{ExtraCmd, vision::Vision};
    let (view, cx) = blank(cx);
    assert!(cx.debug_bounds("vision").is_none());
    view.update_in(cx, |this, window, cx| this.run(Cmd::Extra(ExtraCmd::See(Vision::Gray)), window, cx));
    press_at(cx, "vision");
    view.read_with(cx, |this, _| assert_eq!(this.extra.vision, Vision::Full));
    assert!(cx.debug_bounds("vision").is_none());
}

#[gpui::test]
fn what_a_layer_does_not_have_is_one_row_of_buttons(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    let row = place(cx, "add-stroke").center().y;
    assert_eq!(place(cx, "add-export").center().y, row);
    assert!(cx.debug_bounds("fold-Stroke").is_none() && cx.debug_bounds("fold-Fill").is_some());
    press_at(cx, "add-stroke");
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.get(id).unwrap().stroke.paints.len(), 1));
    assert!(cx.debug_bounds("fold-Stroke").is_some(), "it has a section now");
    press(cx, "z");
    assert!(cx.debug_bounds("fold-Stroke").is_none(), "one step takes it back");
}

#[gpui::test]
fn sections_fold_and_rare_settings_open_on_demand(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    rectangle(&view, cx, (100., 100.), (200., 200.));
    assert!(cx.debug_bounds("slide-Opacity").is_some());
    press_at(cx, "fold-Appearance");
    assert!(cx.debug_bounds("slide-Opacity").is_none());
    rectangle(&view, cx, (300., 100.), (400., 200.));
    assert!(cx.debug_bounds("slide-Opacity").is_none(), "it stays folded for the next layer");
    press_at(cx, "fold-Appearance");
    assert!(cx.debug_bounds("slide-Opacity").is_some());

    press_at(cx, "add-stroke");
    assert!(cx.debug_bounds("join-1").is_none());
    press_at(cx, "more-Stroke");
    assert!(cx.debug_bounds("join-1").is_some());
    press_at(cx, "join-1");
    press_at(cx, "more-Stroke");
    assert!(cx.debug_bounds("join-1").is_some(), "what is set cannot hide");
}

#[gpui::test]
fn pages_fold_into_one_line(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    assert!(cx.debug_bounds("pages").is_none());
    press_at(cx, "page-line");
    assert!(cx.debug_bounds("pages").is_some());
    press_at(cx, "page-line");
    assert!(cx.debug_bounds("pages").is_none());
    let page = view.read_with(cx, |this, _| this.ed.page());
    view.update_in(cx, |this, window, cx| this.start_rename(page, window, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("pages").is_some(), "a name that is typed can be seen");
    cx.simulate_input("Icons");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |this, _| assert_eq!(this.ed.page_node().name, "Icons"));
    press_at(cx, "page-line");
}

#[gpui::test]
fn the_start_screen_finds_sizes_and_files(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    view.update(cx, |this, cx| this.show_home(cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("size-0").is_some() && cx.debug_bounds("size-3").is_some());
    press_at(cx, "home-search");
    cx.simulate_input("slide");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!(!this.home && this.ed.page_node().children.len() == 1));
    // Templates are in the same list.
    view.update(cx, |this, cx| this.show_home(cx));
    press_at(cx, "home-search");
    cx.simulate_input("money app");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!(!this.home && this.ed.page_node().children.len() > 1));
}

#[gpui::test]
fn the_search_starts_with_what_fits_and_what_was_used(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    view.update_in(cx, |this, window, cx| this.open_finder(window, cx));
    assert_eq!(names(&view, cx)[0], "Frame");
    cx.simulate_keystrokes("escape");
    rectangle(&view, cx, (100., 100.), (200., 200.));
    view.update_in(cx, |this, window, cx| this.open_finder(window, cx));
    assert_eq!(names(&view, cx)[0], "Auto layout");
    cx.simulate_input("duplicate");
    cx.simulate_keystrokes("enter");
    view.update_in(cx, |this, window, cx| this.open_finder(window, cx));
    assert_eq!(names(&view, cx)[..2], ["Duplicate", "Auto layout"]);
}

#[gpui::test]
fn a_tool_says_what_to_do_until_the_page_has_layers(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    assert!(cx.debug_bounds("tool-hint").is_none());
    cx.simulate_keystrokes("p");
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool-hint").is_some());
    for i in 0..4 {
        rectangle(&view, cx, (100. + 50. * i as f32, 100.), (140. + 50. * i as f32, 140.));
    }
    cx.simulate_keystrokes("p");
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool-hint").is_none());
}

#[gpui::test]
fn undo_and_redo_are_on_the_dock(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    rectangle(&view, cx, (100., 100.), (200., 200.));
    press_at(cx, "dock-st-undo");
    view.read_with(cx, |this, _| assert!(this.ed.page_node().children.is_empty() && this.can(Cmd::Redo)));
    press_at(cx, "dock-redo");
    view.read_with(cx, |this, _| assert_eq!(this.ed.page_node().children.len(), 1));
}
