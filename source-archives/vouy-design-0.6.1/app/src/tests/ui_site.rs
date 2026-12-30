//! The Website mode: pages, settings of layers, the preview and the export.

use gpui::Bounds;
use vouy_design_core::doc::*;
use vouy_design_core::site::{SiteChange, SiteLink, link_of, pages, props_of};

use super::*;
use crate::modes::Mode;
use crate::overlays::menus::Menu;
use crate::panels::right::Choice;
use crate::site::{SitePick, SiteText};

#[allow(dead_code)]
#[path = "../../../crates/core/tests/common/sites.rs"]
mod sites;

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

fn type_in(cx: &mut VisualTestContext, name: &'static str, text: &str) {
    press_at(cx, name);
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
    cx.simulate_input(text);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

fn until(view: &Entity<Workspace>, cx: &mut VisualTestContext, done: impl Fn(&Workspace) -> bool) {
    for _ in 0..1500 {
        cx.run_until_parked();
        if view.read_with(cx, |this, _| done(this)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("it took too long");
}

/// The portfolio in the Website mode, in a tall window with nothing selected.
fn portfolio(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (view, cx) = blank(cx);
    cx.simulate_resize(size(px(1280.), px(1700.)));
    view.update(cx, |this, cx| {
        this.ed = sites::portfolio().0;
        this.ed.clear_selection();
        this.tiles.reset();
        this.set_mode(Mode::Site, cx);
    });
    cx.run_until_parked();
    (view, cx)
}

fn choose(cx: &mut VisualTestContext, button: &'static str, row: &'static str) {
    press_at(cx, button);
    press_at(cx, row);
}

#[gpui::test]
fn pages_and_settings_are_changed_in_the_panel(cx: &mut TestAppContext) {
    let (view, cx) = portfolio(cx);
    type_in(cx, "site-Name", "Mira");
    type_in(cx, "site-Address", "mira.example");
    type_in(cx, "site-Narrow", "720");
    view.read_with(cx, |this, _| {
        let s = this.ed.site();
        assert_eq!((s.name.as_str(), s.address.as_str(), s.narrow), ("Mira", "https://mira.example/", 720));
    });
    type_in(cx, "site-Narrow", "9");
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.site().narrow, 720);
        assert!(this.toast.as_ref().unwrap().bad, "it says what is possible");
    });

    press_at(cx, "site-page-1");
    let frame = view.read_with(cx, |this, _| {
        let frame = this.ed.selection()[0];
        assert_eq!(pages(&this.ed.doc)[1].frame, frame);
        frame
    });
    type_in(cx, "site-Slug", "Über mich");
    let slug = view.read_with(cx, |this, _| pages(&this.ed.doc).iter().find(|p| p.frame == frame).unwrap().page.slug.clone());
    assert!(!slug.is_empty() && !slug.contains(' '), "{slug}");
    type_in(cx, "site-Description", "Who draws here");
    press_at(cx, "page-remove");
    view.read_with(cx, |this, _| assert!(pages(&this.ed.doc).iter().all(|p| p.frame != frame)));
    press_at(cx, "page-add");
    view.read_with(cx, |this, _| assert!(pages(&this.ed.doc).iter().any(|p| p.frame == frame)));
    press(cx, "z");
    press(cx, "z");
    view.read_with(cx, |this, _| {
        let p = pages(&this.ed.doc).into_iter().find(|p| p.frame == frame).unwrap();
        assert_eq!((p.page.slug, p.page.description.as_str()), (slug, "Who draws here"), "each change was one step");
    });
}

#[gpui::test]
fn layers_get_links_and_effects(cx: &mut TestAppContext) {
    let (view, cx) = portfolio(cx);
    let id = view.update(cx, |this, cx| {
        let home = pages(&this.ed.doc)[0].frame;
        let id = this.ed.doc.get(home).unwrap().children[0];
        this.ed.set_site_link(id, None).unwrap();
        this.ed.change_site(&[id], &SiteChange { reveal: Some(SiteReveal::None), ..Default::default() }).unwrap();
        this.ed.select([id]);
        cx.notify();
        id
    });
    choose(cx, "site-pick-Link", "choice-2");
    view.read_with(cx, |this, _| {
        let second = pages(&this.ed.doc)[1].frame;
        assert_eq!(link_of(&this.ed.doc, id), Some(SiteLink::Page(second)));
    });
    press_at(cx, "site-pick-Link");
    let last = view.read_with(cx, |this, _| pages(&this.ed.doc).len() + 3);
    press_at(cx, format!("choice-{last}").leak());
    type_in(cx, "site-Url", "+47 22 33 44 55");
    view.read_with(cx, |this, _| assert_eq!(link_of(&this.ed.doc, id), Some(SiteLink::Contact("tel:+4722334455".into()))));
    type_in(cx, "site-Url", "mira@example.com");
    view.read_with(cx, |this, _| assert_eq!(link_of(&this.ed.doc, id), Some(SiteLink::Contact("mailto:mira@example.com".into()))));

    choose(cx, "site-pick-Reveal", "choice-2");
    choose(cx, "site-pick-Hover", "choice-1");
    choose(cx, "site-pick-Tag", "choice-3");
    choose(cx, "site-pick-Drift", "choice-1");
    press_at(cx, "switch-Gives way when pressed");
    view.read_with(cx, |this, _| {
        let p = props_of(&this.ed.doc, id).into_owned();
        assert_eq!((p.reveal, p.hover, p.tag, p.parallax, p.press), (SiteReveal::Rise, SiteHover::Lift, SiteTag::Section, 0.15, true));
    });
}

#[gpui::test]
fn a_picture_can_be_described(cx: &mut TestAppContext) {
    let (view, cx) = portfolio(cx);
    let id = view.update(cx, |this, cx| {
        let picture = |n: &&Node| n.children.is_empty() && n.fills.iter().any(|p| matches!(p.kind, PaintKind::Image { .. }));
        let id = this.ed.doc.nodes.values().find(picture).unwrap().id;
        this.ed.select([id]);
        cx.notify();
        id
    });
    type_in(cx, "site-Alt", "A harbour at dawn");
    view.read_with(cx, |this, _| assert_eq!(props_of(&this.ed.doc, id).alt.as_deref(), Some("A harbour at dawn")));
    press_at(cx, "switch-Only decoration");
    view.read_with(cx, |this, _| assert_eq!(props_of(&this.ed.doc, id).alt.as_deref(), Some("")));
}

#[gpui::test]
fn a_site_can_start_from_nothing(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_resize(size(px(1280.), px(1700.)));
    view.update(cx, |this, cx| this.set_mode(Mode::Site, cx));
    press_at(cx, "site-start");
    let page = view.read_with(cx, |this, _| {
        assert_eq!(pages(&this.ed.doc).len(), 1);
        this.ed.selection()[0]
    });
    press_at(cx, "block-prices");
    press_at(cx, "block-quote");
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.selection(), [page]);
        let names: Vec<_> = this.ed.doc.get(page).unwrap().children.iter().map(|c| this.name_of_layer(*c)).collect();
        assert_eq!(names[names.len() - 3..], ["Prices", "Quote", "Footer"]);
    });
}

#[gpui::test]
fn a_problem_leads_to_its_layer(cx: &mut TestAppContext) {
    let (view, cx) = portfolio(cx);
    view.update(cx, |this, cx| {
        let frame = pages(&this.ed.doc)[1].frame;
        this.ed.set_site_page(frame, Some(SitePage::default())).unwrap();
        cx.notify();
    });
    press_at(cx, "site-problem-0");
    view.read_with(cx, |this, _| assert_eq!(this.ed.selection().len(), 1));
}

#[gpui::test]
fn the_site_is_saved_and_nothing_is_replaced_without_an_answer(cx: &mut TestAppContext) {
    let (view, cx) = portfolio(cx);
    let dir = home().join("site-out");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("mine.txt"), "mine").unwrap();
    let run = |cx: &mut VisualTestContext| view.update(cx, |this, cx| this.export_site(dir.clone(), cx));
    run(cx);
    until(&view, cx, |this| !this.site.busy);
    let made: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).filter(|p| p.is_dir()).collect();
    let [folder] = &made[..] else { panic!("one folder, next to the other file: {made:?}") };
    let start = folder.join("index.html");
    assert!(std::fs::read_to_string(&start).unwrap().to_lowercase().starts_with("<!doctype html>"));

    view.update(cx, |this, _| this.dialog = None);
    std::fs::write(&start, "changed by hand").unwrap();
    run(cx);
    until(&view, cx, |this| matches!(this.dialog, Some(Dialog::SiteReplace(..))));
    press_at(cx, "answer-Cancel");
    assert_eq!(std::fs::read_to_string(&start).unwrap(), "changed by hand");
    run(cx);
    until(&view, cx, |this| matches!(this.dialog, Some(Dialog::SiteReplace(..))));
    press_at(cx, "answer-Replace");
    until(&view, cx, |this| !this.site.busy);
    assert_ne!(std::fs::read_to_string(&start).unwrap(), "changed by hand");
    assert_eq!(std::fs::read_to_string(dir.join("mine.txt")).unwrap(), "mine");
}

#[gpui::test]
fn the_preview_opens_only_on_a_click(cx: &mut TestAppContext) {
    let (view, cx) = portfolio(cx);
    assert!(cx.opened_url().is_none());
    for _ in 0..2 {
        press_at(cx, "site-preview");
        until(&view, cx, |this| !this.site.busy);
        let url = cx.opened_url().unwrap();
        assert!(url.starts_with("file:///") && url.ends_with("/site-preview/index.html"), "{url}");
    }
    assert!(vouy_design_core::paths::data_dir().join("site-preview/index.html").is_file());
}

#[gpui::test]
fn the_header_exports_the_site_in_this_mode(cx: &mut TestAppContext) {
    let (view, cx) = portfolio(cx);
    press_at(cx, "export");
    view.read_with(cx, |this, _| assert!(!matches!(this.dialog, Some(Dialog::Export(_))), "not the export of pictures"));
    assert!(cx.did_prompt_for_new_path() || cx.did_prompt_for_paths());
    view.update(cx, |this, cx| {
        this.dialog = None;
        this.set_mode(Mode::Design, cx);
    });
    press_at(cx, "export");
    view.read_with(cx, |this, _| assert!(matches!(this.dialog, Some(Dialog::Export(_)))));
}

#[gpui::test]
fn every_field_of_the_mode_has_a_name(cx: &mut TestAppContext) {
    let (view, cx) = portfolio(cx);
    let id = view.read_with(cx, |this, _| pages(&this.ed.doc)[0].frame);
    let fields = [SiteText::Name, SiteText::Address, SiteText::Language, SiteText::Narrow, SiteText::Slug(id), SiteText::Title(id), SiteText::Alt(id)];
    let names: std::collections::HashSet<&str> = fields.iter().map(|f| Key::Site(*f).name()).collect();
    assert_eq!(names.len(), fields.len());
}

#[test]
fn pictures_of_the_website_mode() {
    let Some(dir) = std::env::var_os("VOUY_DESIGN_SHOTS").map(|d| PathBuf::from(d).join("site")) else { return };
    home();
    std::fs::create_dir_all(&dir).unwrap();
    use vouy_design_core::prefs::ThemeChoice::{self, Dark, Light};
    type Setup = fn(&mut Workspace);
    let shots: Vec<(&str, ThemeChoice, (f32, f32), Setup)> = vec![
        ("site-light", Light, (1360., 900.), |_| {}),
        ("site-dark", Dark, (1360., 900.), |_| {}),
        ("site-narrow", Light, (820., 760.), |_| {}),
        ("page-light", Light, (1360., 900.), |this| {
            let frame = pages(&this.ed.doc)[0].frame;
            this.ed.select([frame]);
        }),
        ("start-light", Light, (1360., 900.), |this| {
            this.ed = vouy_design_core::Editor::blank("New site");
        }),
        ("blocks-dark", Dark, (1360., 1100.), |this| {
            this.ed = vouy_design_core::Editor::blank("New site");
            let page = this.ed.add_site_start("Home").unwrap();
            for (block, ..) in [1, 4, 5, 7].map(|i| vouy_design_core::site::Block::ALL[i]) {
                this.ed.add_site_block(page, block, None).unwrap();
            }
            this.ed.select([page]);
        }),
        ("layer-dark", Dark, (1360., 900.), |this| {
            let frame = pages(&this.ed.doc)[0].frame;
            let id = this.ed.doc.get(frame).unwrap().children[0];
            this.ed.set_site_link(id, Some(SiteLink::Contact("mailto:mira@example.com".into()))).unwrap();
            this.ed.select([id]);
        }),
        ("picture-light", Light, (1360., 900.), |this| {
            let id = this.ed.doc.nodes.values().find(|n| n.fills.iter().any(|p| matches!(p.kind, PaintKind::Image { .. }))).unwrap().id;
            this.ed.select([id]);
        }),
        ("menu-light", Light, (1360., 900.), |this| {
            let frame = pages(&this.ed.doc)[0].frame;
            let id = this.ed.doc.get(frame).unwrap().children[0];
            this.ed.select([id]);
            this.menu = Some((Menu::Choose(Choice::Site(SitePick::Link(id))), point(px(1140.), px(200.))));
        }),
        ("replace-dark", Dark, (1360., 900.), |this| {
            this.dialog = Some(Dialog::SiteReplace("/home/mira/portfolio".into(), vec!["404.html".into(), "index.html".into(), "site.css".into()]));
        }),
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
        cx.update_window(window.into(), |view, _, cx| {
            view.downcast::<Workspace>().unwrap().update(cx, |this, cx| {
                crate::theme::Theme::apply(theme, cx);
                this.ed = sites::portfolio().0;
                this.ed.clear_selection();
                this.tiles.reset();
                this.prefs = vouy_design_core::prefs::Prefs { theme, ..Default::default() };
                this.set_mode(Mode::Site, cx);
                setup(this);
                this.fit_pending = true;
                cx.notify();
            });
        })
        .unwrap();
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(16));
            cx.advance_clock(std::time::Duration::from_millis(40));
            cx.update_window(window.into(), |_, window, _| window.refresh()).unwrap();
            cx.run_until_parked();
        }
        cx.capture_screenshot(window.into()).unwrap().save(dir.join(format!("{name}.png"))).unwrap();
        cx.update_window(window.into(), |_, window, _| window.remove_window()).unwrap();
    }
}

#[gpui::test]
fn entries_and_forms_are_set_in_the_panel(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("vouy-design-entries-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Products.csv"), "Name,Price\nLamp,30\nChair,90\n").unwrap();
    let (view, cx) = portfolio(cx);
    let (frame, list, title) = view.update(cx, |this, cx| {
        this.ed = vouy_design_core::Editor::blank("Shop");
        let frame = this.ed.add_site_start("Home").unwrap();
        let named = |this: &Workspace, parent: NodeId, name: &str| {
            let kids = &this.ed.doc.get(parent).unwrap().children;
            kids.iter().copied().find(|c| this.ed.doc.get(*c).unwrap().name == name).unwrap()
        };
        let list = named(this, named(this, frame, "Features"), "Cards");
        let title = named(this, named(this, list, "Card"), "Title");
        this.ed.clear_selection();
        this.add_entries(&dir.join("Products.csv"), cx);
        (frame, list, title)
    });
    place(cx, "site-collection-0");
    let pick = |cx: &mut VisualTestContext, id: NodeId, button: &'static str, row: &'static str| {
        view.update(cx, |this, cx| {
            this.ed.select([id]);
            cx.notify();
        });
        press_at(cx, button);
        press_at(cx, row);
    };
    pick(cx, list, "site-pick-Entries", "choice-1");
    pick(cx, list, "site-pick-Sort", "choice-1");
    type_in(cx, "site-Limit", "1");
    pick(cx, title, "site-pick-BindText", "choice-1");
    view.read_with(cx, |this, _| {
        let l = props_of(&this.ed.doc, list).list.clone().unwrap();
        assert_eq!((l.collection.as_str(), l.sort.as_str(), l.limit), ("Products", "Name", 1));
        assert_eq!(props_of(&this.ed.doc, title).bind.text, "Name");
        let made = vouy_design_core::site::export(&this.ed.doc).unwrap();
        let html = String::from_utf8(made.files.iter().find(|f| f.path == "index.html").unwrap().bytes.clone()).unwrap();
        assert!(html.contains(">Chair<") && !html.contains(">Lamp<") && !html.contains("The first reason"));
    });
    std::fs::write(dir.join("Products.csv"), "Name,Price\nBed,300\n").unwrap();
    view.update(cx, |this, cx| {
        this.ed.clear_selection();
        cx.notify();
    });
    press_at(cx, "site-again-0");
    view.read_with(cx, |this, _| assert_eq!(this.ed.site().collections[0].entries.len(), 1));
    let form = view.update(cx, |this, _| {
        let section = this.ed.add_site_block(frame, vouy_design_core::site::Block::Form, None).unwrap();
        this.ed.doc.get(section).unwrap().children[1]
    });
    pick(cx, form, "site-pick-NewField", "choice-3");
    let field = view.read_with(cx, |this, _| *vouy_design_core::site::forms::fields_of(&this.ed.doc, form).last().unwrap());
    view.update(cx, |this, cx| {
        this.ed.select([field]);
        cx.notify();
    });
    type_in(cx, "site-Options", "Red, Blue");
    view.update(cx, |this, cx| {
        this.ed.select([form]);
        cx.notify();
    });
    type_in(cx, "site-SendTo", "me@example.com");
    view.read_with(cx, |this, _| {
        assert_eq!(props_of(&this.ed.doc, field).field.clone().unwrap().options, ["Red", "Blue"]);
        assert_eq!(props_of(&this.ed.doc, form).form.clone().unwrap().action, "mailto:me@example.com");
    });
    press_at(cx, "site-pick-NewField");
    let names =
        [SiteText::EntrySlug(form), SiteText::Limit(form), SiteText::SendTo(form), SiteText::Label(form), SiteText::Placeholder(form), SiteText::Options(form)];
    assert!(names.iter().all(|n| !n.name().is_empty()));
    std::fs::remove_dir_all(&dir).unwrap();
}
