//! Blocks in the assets, templates on the start screen and the review, driven by the mouse and the keys.

use std::collections::BTreeMap;

use gpui::Bounds;
use vouy_design_core::blocks;
use vouy_design_core::ops::Write;
use vouy_design_core::prefs::ThemeChoice::{self, Dark, Light};

use super::*;
use crate::panels::left::LeftTab;

fn place(cx: &mut VisualTestContext, name: &'static str) -> Bounds<Pixels> {
    cx.run_until_parked();
    cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not on screen"))
}

fn press_at(cx: &mut VisualTestContext, name: &'static str) {
    let p = place(cx, name).center();
    cx.simulate_mouse_move(p, None, Modifiers::default());
    cx.simulate_click(p, Modifiers::default());
    cx.run_until_parked();
}

fn write(this: &mut Workspace, markup: &str) -> Vec<NodeId> {
    let page = this.ed.page();
    this.ed.write_markup(markup, Write::Into { parent: page, index: None }, &BTreeMap::new()).unwrap().roots
}

const FLAWED: &str = r#"<col name="Home" w=390 h=844 p=24 gap=16 fill=#FFFFFF><text size=28 weight=700>Evening walk</text>
<text color=#B5B5B5>Pale words are hard to read</text><text size=8>Tiny words are too</text><button h=30>Start</button><rect name="Old picture" size=60 hidden/></col>"#;

#[gpui::test]
fn blocks_are_added_by_click_drag_and_enter(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_resize(size(px(1280.), px(3200.)));
    cx.simulate_keystrokes("alt-2");
    press_at(cx, "assets-Blocks");
    let tops = |cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.ed.page_node().children.clone());
    press_at(cx, "block-chat");
    let chat = only(&view, cx);
    assert_eq!(tops(cx), [chat]);
    press(cx, "z");
    assert!(tops(cx).is_empty() && view.read_with(cx, |this, _| this.ed.variable_collections().is_empty()), "one step");

    let screen = view.update(cx, |this, cx| {
        let id = write(this, "<col name=Screen w=390 h=800 fill=#FFFFFF><row name=One w=fill h=200/><row name=Two w=fill h=200/></col>")[0];
        cx.notify();
        id
    });
    // A drag puts it between the two parts of the screen.
    let tile = place(cx, "block-list").center();
    let to = at(&view, cx, 200., 190.);
    let keys = Modifiers::default();
    cx.simulate_mouse_move(tile, None, keys);
    cx.simulate_mouse_down(tile, MouseButton::Left, keys);
    cx.simulate_mouse_move(point(tile.x + px(30.), tile.y), MouseButton::Left, keys);
    cx.simulate_mouse_move(to, MouseButton::Left, keys);
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert_eq!(this.shelf.landing, Some((screen, 1))));
    cx.simulate_mouse_up(to, MouseButton::Left, keys);
    cx.run_until_parked();
    let list = only(&view, cx);
    view.read_with(cx, |this, _| {
        let kids = &this.ed.doc.get(screen).unwrap().children;
        assert_eq!((kids.len(), kids[1], this.ed.bounds(list).unwrap().w), (3, list, 390.));
    });
    // With a screen chosen, a click adds to its end.
    view.update(cx, |this, _| this.ed.select([screen]));
    press_at(cx, "block-tab-bar");
    let bar = only(&view, cx);
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.get(screen).unwrap().children.last(), Some(&bar)));

    let field = view.read_with(cx, |this, _| this.fields[&Key::AssetSearch].0.clone());
    cx.update(|window, cx| field.update(cx, |f, cx| f.edit(window, cx)));
    cx.simulate_input("questions");
    cx.run_until_parked();
    assert!(cx.debug_bounds("block-chat").is_none() && cx.debug_bounds("block-faq").is_some());
    press_at(cx, "assets-Components");
    assert!(cx.debug_bounds("block-faq").is_none());
}

#[gpui::test]
fn the_palette_adds_blocks_and_opens_the_review(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let say = |cx: &mut VisualTestContext, words: &str| {
        press(cx, "k");
        cx.run_until_parked();
        cx.simulate_input(words);
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    };
    say(cx, "call to action");
    let made = only(&view, cx);
    view.read_with(cx, |this, _| assert_eq!(this.ed.bounds(made).unwrap().w, 1440.));
    say(cx, "review the page");
    place(cx, "review-close");
    view.read_with(cx, |this, _| assert!(this.left_tab == LeftTab::Review && this.review.found.is_empty()));
}

#[gpui::test]
fn a_template_is_the_start_of_a_document(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_resize(size(px(1280.), px(2000.)));
    view.update(cx, |this, cx| this.show_home(cx));
    press_at(cx, "all-templates");
    press_at(cx, "kind-Slides");
    assert!(cx.debug_bounds("template-pitch").is_some() && cx.debug_bounds("template-phone-app").is_none());
    press_at(cx, "kind-All");
    for b in blocks::templates() {
        assert!(cx.debug_bounds(Box::leak(format!("template-{}", b.id).into_boxed_str())).is_some(), "{}", b.id);
    }
    press_at(cx, "template-phone-app");
    view.read_with(cx, |this, _| {
        assert!(!this.home && !this.ed.is_dirty() && !this.ed.can_undo());
        assert_eq!(this.ed.page_node().children.len(), 5);
    });
    for _ in 0..400 {
        cx.run_until_parked();
        if view.read_with(cx, |this, _| this.shelf.blocks.len()) == blocks::templates().count() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("the pictures did not arrive");
}

#[gpui::test]
fn the_review_selects_and_repairs(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    view.update(cx, |this, _| write(this, FLAWED));
    cx.simulate_keystrokes("alt-6");
    place(cx, "finding-3");
    let kinds = |cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.review.found.iter().map(|f| f.kind.name()).collect::<Vec<_>>());
    assert_eq!(kinds(cx), ["contrast", "touch_target", "small_text", "hidden"]);
    press_at(cx, "finding-1");
    let button = only(&view, cx);
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.get(button).unwrap().name, "Button Start"));
    press_at(cx, "fix-1");
    assert_eq!(kinds(cx), ["contrast", "small_text", "hidden"]);
    press_at(cx, "review-fix-all");
    assert!(kinds(cx).is_empty() && cx.debug_bounds("review-fix-all").is_none());
    press(cx, "z");
    assert_eq!(kinds(cx).len(), 3, "all were one step");
    press_at(cx, "review-close");
    view.read_with(cx, |this, _| assert_eq!(this.left_tab, LeftTab::Layers));
}

/// Saves pictures of this file's surfaces when `VOUY_DESIGN_SHOTS` names a folder. Needs a Vulkan driver.
#[test]
fn pictures_of_blocks_and_review() {
    let Some(dir) = std::env::var_os("VOUY_DESIGN_SHOTS").map(PathBuf::from) else { return };
    home();
    std::fs::create_dir_all(&dir).unwrap();
    type Setup = fn(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>);
    const WIDE: (f32, f32) = (1280., 820.);
    let shelf: Setup = |this, window, cx| {
        write(this, FLAWED);
        this.shelf.show_blocks = true;
        this.run(Cmd::Tab(LeftTab::Assets), window, cx);
    };
    let review: Setup = |this, window, cx| {
        write(this, FLAWED);
        this.run(Cmd::Tab(LeftTab::Review), window, cx);
    };
    let shots: [(&str, ThemeChoice, (f32, f32), Setup); 10] = [
        ("blocks-light", Light, WIDE, shelf),
        ("blocks-dark", Dark, (1280., 1700.), shelf),
        ("blocks-narrow", Light, (820., 640.), shelf),
        ("review-light", Light, WIDE, review),
        ("review-dark", Dark, WIDE, review),
        ("review-done", Light, WIDE, |this, window, cx| {
            write(this, "<col name=Home w=390 h=844 p=24 fill=#FFFFFF><text size=28>All is well</text></col>");
            this.run(Cmd::Tab(LeftTab::Review), window, cx);
        }),
        ("templates-light", Light, (1280., 1300.), |this, _, cx| {
            this.show_home(cx);
            this.show_templates(Some(crate::shell::templates::Sort::All), cx)
        }),
        ("templates-dark", Dark, (1280., 900.), |this, _, cx| this.show_home(cx)),
        ("templates-narrow", Light, (760., 900.), |this, _, cx| this.show_home(cx)),
        ("started", Light, WIDE, |this, _, cx| this.start_from(blocks::find("phone-app").unwrap(), cx)),
    ];
    let mut cx = gpui::HeadlessAppContext::with_platform(
        std::sync::Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("fallback")),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(crate::start);
    for (name, theme, (w, h), setup) in shots {
        let window = cx.open_window(size(px(w), px(h)), |window, cx| crate::build(OpenRequest::default(), window, cx)).unwrap();
        cx.run_until_parked();
        let with = |cx: &mut gpui::HeadlessAppContext, act: &dyn Fn(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>)| {
            cx.update_window(window.into(), |view, window, cx| view.downcast::<Workspace>().unwrap().update(cx, |this, cx| act(this, window, cx))).unwrap();
        };
        with(&mut cx, &|this, window, cx| {
            crate::theme::Theme::apply(theme, cx);
            this.ed = crate::workspace::blank(cx);
            this.tiles.reset();
            this.prefs = vouy_design_core::prefs::Prefs { theme, ..Default::default() };
            setup(this, window, cx);
            this.fit_pending = true;
            cx.notify();
        });
        for _ in 0..600 {
            std::thread::sleep(std::time::Duration::from_millis(16));
            cx.advance_clock(std::time::Duration::from_millis(40));
            cx.update_window(window.into(), |_, window, _| window.refresh()).unwrap();
            cx.run_until_parked();
            let ready = std::cell::Cell::new(false);
            with(&mut cx, &|this, _, _| {
                let wanted = if this.shelf.show_blocks { blocks::all().len() } else { 4 };
                ready.set(!(this.home || this.shelf.show_blocks) || this.shelf.blocks.len() >= wanted)
            });
            if ready.get() {
                break;
            }
        }
        for _ in 0..25 {
            std::thread::sleep(std::time::Duration::from_millis(16));
            cx.advance_clock(std::time::Duration::from_millis(40));
            cx.update_window(window.into(), |_, window, _| window.refresh()).unwrap();
            cx.run_until_parked();
        }
        cx.capture_screenshot(window.into()).unwrap().save(dir.join(format!("{name}.png"))).unwrap();
        cx.update_window(window.into(), |_, window, _| window.remove_window()).unwrap();
    }
}
