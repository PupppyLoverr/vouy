//! The Inspect tab, export settings, files from Figma.

use std::path::Path;

use gpui::{Bounds, ExternalPaths, FileDropEvent};
use vouy_design_core::doc::*;
use vouy_design_core::ops::Code;
use vouy_design_core::prefs::ThemeChoice;

use super::*;
use crate::overlays::notes::Notes;
use crate::panels::right::RightTab;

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

fn copied(cx: &mut VisualTestContext) -> String {
    cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default()
}

fn presets(view: &Entity<Workspace>, cx: &mut VisualTestContext, id: NodeId) -> Vec<ExportPreset> {
    view.read_with(cx, |this, _| this.ed.doc.nodes[&id].export_settings.clone())
}

fn type_into(view: &Entity<Workspace>, cx: &mut VisualTestContext, key: Key, text: &str) {
    focus_field(view, cx, key);
    press(cx, "a");
    cx.simulate_input(text);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

fn wait(view: &Entity<Workspace>, cx: &mut VisualTestContext) {
    for _ in 0..500 {
        cx.run_until_parked();
        if view.read_with(cx, |this, _| !this.file.opening) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the file never opened");
}

fn names(dir: &Path) -> Vec<String> {
    let mut all: Vec<_> = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
    all.sort();
    all
}

const FIGMA: &str = r#"{"name": "x", "document": {"id": "0:0", "type": "DOCUMENT", "children": [{"id": "0:1", "type": "CANVAS", "name": "Home", "children": [
    {"id": "1:1", "type": "RECTANGLE", "name": "Box", "size": {"x": 30, "y": 20}}, {"id": "1:2", "type": "WIDGET", "name": "W"}]}]}}"#;

#[gpui::test]
fn inspect_shows_and_copies_what_a_developer_needs(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (220., 180.));
    let rev = view.read_with(cx, |this, _| this.ed.rev());
    press_at(cx, "tab-Inspect");
    view.read_with(cx, |this, _| assert!(this.right_tab == RightTab::Inspect));
    press_at(cx, "measure-Width");
    assert_eq!(copied(cx), "120px");
    press_at(cx, "used-color-0");
    assert_eq!(copied(cx), "#D9D9D9");
    for (button, code, part) in [
        ("code-CSS", Code::Css, "width: 120px;"),
        ("code-Tailwind", Code::Tailwind, "class=\""),
        ("code-HTML", Code::Html, "style=\""),
        ("code-React", Code::React, "export function"),
    ] {
        press_at(cx, button);
        press_at(cx, "copy-code");
        let text = copied(cx);
        assert!(text.contains(part), "{button}: {text}");
        view.read_with(cx, |this, _| assert_eq!(text, this.ed.code(id, code).unwrap()));
    }
    view.read_with(cx, |this, _| assert_eq!(this.ed.rev(), rev, "looking changes nothing"));

    // The code follows the layer.
    press_at(cx, "code-CSS");
    view.update(cx, |this, cx| {
        this.ed.edit_nodes(&[id], |n| n.opacity = 0.5).unwrap();
        cx.notify();
    });
    press_at(cx, "copy-code");
    assert!(copied(cx).contains("opacity: 0.5;"));
    cx.simulate_keystrokes("alt-8");
    view.read_with(cx, |this, _| assert!(this.right_tab == RightTab::Design));
    cx.simulate_keystrokes("alt-0");
    view.read_with(cx, |this, _| assert!(this.right_tab == RightTab::Inspect));
}

#[gpui::test]
fn inspect_copies_variables(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_keystrokes("alt-0");
    cx.run_until_parked();
    assert!(cx.debug_bounds("copy-tokens").is_none(), "nothing to copy yet");
    view.update(cx, |this, cx| {
        let set = this.ed.add_variable_collection("Theme").unwrap();
        this.ed.add_variable(&set, "accent/main", VariableKind::Color, None).unwrap();
        cx.notify();
    });
    press_at(cx, "copy-tokens");
    assert!(copied(cx).contains("--accent-main:"), "{}", copied(cx));
    press_at(cx, "tokens-json");
    press_at(cx, "copy-tokens");
    view.read_with(cx, |this, _| assert!(this.ed.tokens_json().contains("accent")));
    let text = copied(cx);
    view.read_with(cx, |this, _| assert_eq!(text, this.ed.tokens_json()));
}

#[gpui::test]
fn export_settings_are_edited_and_undone(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (140., 130.));
    press_at(cx, "add-export");
    press_at(cx, "add-export");
    let made = presets(&view, cx, id);
    assert_eq!((made.len(), made[1].constraint, made[1].suffix.as_str()), (2, ExportConstraint::Scale(2.), "@2x"));

    type_into(&view, cx, Key::ExportSize(1), "3");
    assert_eq!(presets(&view, cx, id)[1].suffix, "@3x", "the suffix follows the size");
    type_into(&view, cx, Key::ExportSuffix(1), "-big");
    type_into(&view, cx, Key::ExportSize(1), "80w");
    let now = presets(&view, cx, id)[1].clone();
    assert_eq!((now.constraint, now.suffix.as_str()), (ExportConstraint::Width(80.), "-big"), "a suffix written by hand stays");
    type_into(&view, cx, Key::ExportSize(1), "wide");
    assert_eq!(presets(&view, cx, id)[1], now);
    view.read_with(cx, |this, _| assert!(this.toast.as_ref().is_some_and(|t| t.bad && t.text.contains("512w"))));

    press_at(cx, "export-format-0");
    view.read_with(cx, |this, _| assert!(this.menu.is_some()));
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |this, _| assert!(this.menu.is_none() && this.ed.top_selection() == [id], "Escape closes only the menu"));
    view.update(cx, |this, cx| this.change_preset(0, cx, |p| p.format = ExportFileFormat::Svg));
    cx.run_until_parked();
    assert!(cx.debug_bounds("export-sizes-0").is_none() && cx.debug_bounds("export-sizes-1").is_some(), "an SVG has no scale");
    press_at(cx, "remove-export-0");
    assert_eq!(presets(&view, cx, id), std::slice::from_ref(&now));
    press(cx, "z");
    assert_eq!(presets(&view, cx, id).len(), 2);
    press(cx, "shift-z");
    assert_eq!(presets(&view, cx, id).len(), 1);

    // A second layer without settings differs, and one click clears both.
    rectangle(&view, cx, (200., 100.), (240., 130.));
    press(cx, "a");
    press_at(cx, "clear-exports");
    assert!(presets(&view, cx, id).is_empty());
}

#[gpui::test]
fn export_all_writes_every_setting_and_keeps_older_files(cx: &mut TestAppContext) {
    let dir = home().join("all");
    std::fs::create_dir_all(&dir).unwrap();
    let (view, cx) = blank(cx);
    press(cx, "alt-e");
    view.read_with(cx, |this, _| assert!(this.dialog.is_none() && this.toast.as_ref().is_some_and(|t| t.text.contains("No layer has export settings"))));
    let id = rectangle(&view, cx, (100., 100.), (140., 130.));
    for _ in 0..3 {
        press_at(cx, "add-export");
    }
    view.update(cx, |this, cx| this.change_preset(2, cx, |p| (p.format, p.suffix) = (ExportFileFormat::Pdf, String::new())));
    press_at(cx, "export-these");
    view.read_with(cx, |this, _| {
        let Some(Dialog::Export(job)) = &this.dialog else { panic!("no export dialog") };
        assert_eq!(job.wanted(this.ed.page()).len(), 3);
    });
    cx.simulate_keystrokes("escape");

    let first = view.read_with(cx, |this, _| this.ed.page());
    view.update(cx, |this, _| {
        this.ed.add_page(Some("Second")).unwrap();
    });
    let go = |cx: &mut VisualTestContext, here: bool| {
        press(cx, "alt-e");
        view.update(cx, |this, _| {
            let Some(Dialog::Export(job)) = &mut this.dialog else { panic!("no export dialog") };
            job.dir = dir.clone();
        });
        if here {
            press_at(cx, "This page");
        }
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    };
    go(cx, false);
    let name = view.read_with(cx, |this, _| this.ed.doc.nodes[&id].name.clone());
    assert_eq!(names(&dir), [format!("{name}.pdf"), format!("{name}.png"), format!("{name}@2x.png")]);
    assert_eq!(image::image_dimensions(dir.join(format!("{name}@2x.png"))).unwrap(), (80, 60));
    std::fs::write(dir.join(format!("{name}.pdf")), "mine").unwrap();
    go(cx, false);
    assert_eq!(names(&dir).len(), 6);
    assert_eq!(std::fs::read(dir.join(format!("{name}.pdf"))).unwrap(), b"mine");

    view.update(cx, |this, _| {
        let other = this.ed.doc.pages.iter().copied().find(|p| *p != first).unwrap();
        this.ed.set_page(other).unwrap();
    });
    go(cx, true);
    view.read_with(cx, |this, _| assert!(this.toast.as_ref().is_some_and(|t| t.bad && t.text.contains("nothing to export"))));
    assert_eq!(names(&dir).len(), 6);
}

#[gpui::test]
fn the_pictures_of_the_code_are_exported(cx: &mut TestAppContext) {
    let dir = home().join("code");
    std::fs::create_dir_all(&dir).unwrap();
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (140., 130.));
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 30, 30, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    view.update(cx, |this, cx| {
        let picture = this.ed.add_image(png.into_inner()).unwrap();
        let fill = PaintKind::Image { image_ref: picture.hash, scale_mode: vouy_design_core::doc::ImageScaleMode::Fill, props: Default::default() };
        this.ed.edit_nodes(&[id], |n| n.fills = vec![Paint { kind: fill.clone(), ..Paint::solid(vouy_design_core::doc::Color::BLACK) }]).unwrap();
        this.right_tab = crate::panels::right::RightTab::Inspect;
        cx.notify();
    });
    press_at(cx, "code-assets");
    let wanted = view.update(cx, |this, _| {
        let Some(Dialog::Export(job)) = &mut this.dialog else { panic!("no export dialog") };
        job.dir = dir.clone();
        job.code.clone().unwrap()
    });
    assert_eq!(wanted.len(), 1);
    cx.simulate_keystrokes("enter");
    for _ in 0..200 {
        cx.run_until_parked();
        if view.read_with(cx, |this, _| this.dialog.is_none()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(names(&dir), wanted);
}

#[gpui::test]
fn a_width_fits_its_field_in_the_export_settings(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    rectangle(&view, cx, (100., 100.), (140., 130.));
    press_at(cx, "add-export");
    for (part, text) in [("export-size-0", "1024w"), ("export-suffix-0", "@2x")] {
        let room = place(cx, part).size.width;
        let needs = cx.update(|window, _| {
            let font = gpui::font("Geist");
            let run = gpui::TextRun { len: text.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
            window.text_system().layout_line(text, px(13.), &[run], None).width
        });
        assert!(room >= needs, "{part}: {room:?} for {needs:?}");
    }
}

#[gpui::test]
fn a_dropped_figma_file_opens_with_its_notes(cx: &mut TestAppContext) {
    let path = home().join("Dropped.json");
    std::fs::write(&path, FIGMA).unwrap();
    let (view, cx) = blank(cx);
    let position = at(&view, cx, 100., 100.);
    cx.simulate_event(FileDropEvent::Entered { position, paths: ExternalPaths(vec![path.clone()].into()) });
    cx.simulate_event(FileDropEvent::Submit { position });
    wait(&view, cx);
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.doc.name, "Dropped");
        assert!(matches!(this.dialog, Some(Dialog::Notes(_))) && this.can(Cmd::ImportNotes));
    });
    press_at(cx, "notes-copy");
    assert!(copied(cx).starts_with("Dropped.json\n\nChanged or left out\n- ") && copied(cx).contains("widget"), "{}", copied(cx));
    press_at(cx, "notes-ok");
    view.read_with(cx, |this, _| assert!(this.dialog.is_none()));
    cx.update(|window, cx| view.update(cx, |this, cx| this.run(Cmd::ImportNotes, window, cx)));
    view.read_with(cx, |this, _| assert!(matches!(this.dialog, Some(Dialog::Notes(_)))));
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |this, _| assert!(this.dialog.is_none(), "Enter closes the list"));
}

#[gpui::test]
fn a_dropped_web_page_opens_as_layers(cx: &mut TestAppContext) {
    let path = home().join("Landing page.html");
    std::fs::write(&path, "<title>Tea</title><style>main{display:flex;gap:20px}</style><main><h1>Green tea</h1><p>From the hills.</p></main><script></script>")
        .unwrap();
    let (view, cx) = blank(cx);
    let position = at(&view, cx, 100., 100.);
    cx.simulate_event(FileDropEvent::Entered { position, paths: ExternalPaths(vec![path].into()) });
    cx.simulate_event(FileDropEvent::Submit { position });
    wait(&view, cx);
    view.read_with(cx, |this, _| {
        assert_eq!((this.ed.doc.name.as_str(), this.ed.page_node().children.len()), ("Landing page", 1));
        assert!(this.ed.doc.nodes.values().any(|n| n.name == "Green tea") && !this.ed.can_undo() && this.ed.is_dirty());
        assert!(matches!(&this.dialog, Some(Dialog::Notes(n)) if n.notes.iter().any(|n| n.contains("script"))));
    });
}

/// A landing page with real texts, colors, a variable and export settings.
fn sample(this: &mut Workspace) -> NodeId {
    poster(this);
    let phone = named(this, "Phone");
    let set = this.ed.add_variable_collection("Theme").unwrap();
    for (name, hex) in [("brand/ink", "#1B2A41"), ("brand/sun", "#FFB454"), ("brand/mist", "#F3F1EC")] {
        let value = VariableValue::Color(Color::from_hex(hex).unwrap());
        let id = this.ed.add_variable(&set, name, VariableKind::Color, Some(value)).unwrap();
        if name == "brand/mist" {
            this.ed.bind(&[phone], "fills/0", &id).unwrap();
        }
    }
    this.ed.select([phone]);
    phone
}

/// Writes pictures of the new surfaces. Runs only when VOUY_DESIGN_SHOTS names a folder.
#[test]
fn pictures_of_handoff() {
    let Some(dir) = std::env::var_os("VOUY_DESIGN_SHOTS").map(std::path::PathBuf::from) else { return };
    home();
    std::fs::create_dir_all(&dir).unwrap();
    type Setup = fn(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>);
    fn exports(this: &mut Workspace) {
        let phone = sample(this);
        for _ in 0..3 {
            let next = vouy_design_core::ops::next_preset(&this.ed.doc.nodes[&phone].export_settings);
            this.ed.add_export_preset(&[phone], next).unwrap();
        }
        let all = &this.ed.doc.nodes[&phone].export_settings;
        let svg = ExportPreset { format: ExportFileFormat::Svg, constraint: ExportConstraint::Scale(1.), suffix: String::new() };
        let last = all.len() - 1;
        this.ed.set_export_preset(&[phone], last, svg).unwrap();
    }
    fn notes(this: &mut Workspace, _: &mut gpui::Window, cx: &mut gpui::Context<Workspace>) {
        poster(this);
        let lines = [
            "3 plugin widgets were left out.",
            "2 videos show their first picture.",
            "1 angular gradient with a transform is close to the original, not the same.",
        ];
        let fonts = ["Inter Display", "SF Pro Text"];
        this.file.notes =
            Some(Notes { file: "Landing page.fig".into(), notes: lines.map(Into::into).to_vec(), fonts: fonts.map(Into::into).to_vec(), pasted: false });
        this.show_notes(cx);
    }
    let shots: [(&str, ThemeChoice, (f32, f32), Setup); 16] = [
        ("inspect-dark", ThemeChoice::Dark, (1280., 980.), |this, _, _| {
            sample(this);
            this.right_tab = RightTab::Inspect;
        }),
        ("inspect-light", ThemeChoice::Light, (1280., 980.), |this, _, _| {
            sample(this);
            (this.right_tab, this.inspect.code) = (RightTab::Inspect, Code::Tailwind);
        }),
        ("inspect-react", ThemeChoice::Dark, (1280., 980.), |this, _, _| {
            sample(this);
            let text = named(this, "Hill");
            this.ed.select([text]);
            (this.right_tab, this.inspect.code) = (RightTab::Inspect, Code::React);
        }),
        ("inspect-page", ThemeChoice::Light, (1280., 980.), |this, _, _| {
            sample(this);
            this.ed.select([]);
            this.right_tab = RightTab::Inspect;
        }),
        ("inspect-many", ThemeChoice::Dark, (1280., 820.), |this, _, _| {
            sample(this);
            let ids = [named(this, "Hill"), named(this, "Pond")];
            this.ed.select(ids);
            (this.right_tab, this.inspect.code) = (RightTab::Inspect, Code::Html);
        }),
        ("inspect-narrow", ThemeChoice::Light, (820., 600.), |this, _, _| {
            sample(this);
            this.right_tab = RightTab::Inspect;
        }),
        ("inspect-empty", ThemeChoice::Dark, (1280., 820.), |this, _, _| this.right_tab = RightTab::Inspect),
        ("export-section", ThemeChoice::Dark, (1280., 1240.), |this, _, _| exports(this)),
        ("export-section-light", ThemeChoice::Light, (960., 1240.), |this, _, _| exports(this)),
        ("export-all", ThemeChoice::Light, (1280., 820.), |this, window, cx| {
            exports(this);
            let page = this.ed.page();
            this.ed.add_page(Some("Icons")).unwrap();
            this.ed.set_page(page).unwrap();
            this.run(Cmd::ExportAll, window, cx);
        }),
        ("export-dialog", ThemeChoice::Dark, (1280., 820.), |this, window, cx| {
            sample(this);
            this.show_export(window, cx);
        }),
        ("figma-notes", ThemeChoice::Dark, (1280., 820.), notes),
        ("figma-notes-narrow", ThemeChoice::Light, (720., 480.), notes),
        ("folder-ready", ThemeChoice::Dark, (1280., 820.), |this, _, cx| super::ui_figma::show(this, false, cx)),
        ("folder-report", ThemeChoice::Light, (1280., 820.), |this, _, cx| super::ui_figma::show(this, true, cx)),
        ("home-figma", ThemeChoice::Light, (1280., 820.), |this, _, cx| this.show_home(cx)),
    ];
    let only = std::env::var("VOUY_DESIGN_ONLY").unwrap_or_default();
    let mut cx = gpui::HeadlessAppContext::with_platform(
        std::sync::Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("fallback")),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(crate::start);
    recent_files();
    for (name, theme, (w, h), setup) in shots.into_iter().filter(|(name, ..)| name.contains(&only)) {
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
