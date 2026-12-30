//! Repeat grids, data in designs and color tools, driven by the mouse and the keys.

use gpui::{Bounds, ClipboardItem};
use vouy_design_core::Editor;
use vouy_design_core::doc::*;
use vouy_design_core::ops::arrows::{ArrowLine, ArrowLook};
use vouy_design_core::ops::{Repeat, Sample, Source};

use super::*;
use crate::extra::vision::Vision;
use crate::extra::{ExtraCmd, ExtraSheet};
use crate::overlays::picker::Target;
use crate::panels::right::Exact;

fn press_at(cx: &mut VisualTestContext, name: &'static str) {
    cx.run_until_parked();
    let bounds: Bounds<Pixels> = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not on screen"));
    cx.simulate_mouse_move(bounds.center(), None, Modifiers::default());
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

fn paint(ed: &mut Editor, id: NodeId, color: &str) {
    ed.edit_nodes(&[id], |n| crate::panels::right::edit_paints(n, false, |p| *p = vec![Paint::solid(Color::from_hex(color).unwrap())])).unwrap();
}

/// `at` is a point of the page, and the text goes into the frame there.
fn words(ed: &mut Editor, name: &str, text: &str, at: (f32, f32), size: f32, color: &str) -> NodeId {
    let id = vouy_design_core::canvas::new_text(ed, Vec2::new(at.0, at.1)).unwrap();
    ed.set_text(id, text).unwrap();
    ed.edit_nodes(&[id], |n| {
        if let NodeKind::Text(t) = &mut n.kind {
            t.style.font_size = size;
        }
    })
    .unwrap();
    ed.rename(id, name).unwrap();
    paint(ed, id, color);
    id
}

/// A card with a picture and three texts.
fn card(ed: &mut Editor) -> NodeId {
    let page = ed.page();
    let card = ed.insert(Node::frame(NodeId(0), Rect::new(100., 100., 220., 210.)), page, None).unwrap();
    ed.rename(card, "Card").unwrap();
    ed.edit_nodes(&[card], |n| {
        n.corner_radii = [14.; 4];
        if let NodeKind::Frame(f) = &mut n.kind {
            f.clips_content = true;
        }
    })
    .unwrap();
    paint(ed, card, "FFFFFF");
    let photo = ed.insert(Node { kind: NodeKind::Rectangle, ..Node::frame(NodeId(0), Rect::new(0., 0., 220., 110.)) }, card, None).unwrap();
    ed.rename(photo, "Photo").unwrap();
    paint(ed, photo, "DDE6F5");
    words(ed, "Name", "Name", (116., 224.), 16., "111318");
    words(ed, "City", "City", (116., 250.), 12.5, "8A8F9A");
    words(ed, "Price", "$0", (116., 276.), 14., "111318");
    ed.select([card]);
    card
}

fn grid(view: &Entity<Workspace>, cx: &mut VisualTestContext) -> Repeat {
    cx.run_until_parked();
    view.read_with(cx, |this, _| this.repeat_now().expect("a grid is selected"))
}

fn contents(view: &Entity<Workspace>, cx: &mut VisualTestContext, name: &str) -> Vec<String> {
    view.read_with(cx, |this, _| {
        let grid = this.ed.selection()[0];
        let kids = &this.ed.doc.get(grid).unwrap().children;
        let find = |card: &NodeId| this.ed.doc.get(*card)?.children.iter().filter_map(|c| this.ed.doc.get(*c)).find(|n| n.name == name);
        kids.iter().filter_map(find).filter_map(|n| n.kind.any_text().map(|t| t.content.clone())).collect()
    })
}

fn with_card(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (view, cx) = blank(cx);
    cx.simulate_resize(size(px(1400.), px(1500.)));
    view.update(cx, |this, cx| {
        card(&mut this.ed);
        cx.notify();
    });
    cx.run_until_parked();
    (view, cx)
}

fn handle(view: &Entity<Workspace>, cx: &mut VisualTestContext, right: bool) -> Point<Pixels> {
    cx.run_until_parked();
    view.read_with(cx, |this, _| this.repeat_handles().into_iter().find(|(r, _)| *r == right).expect("the handle is there").1)
}

#[gpui::test]
fn a_grid_grows_with_its_handles(cx: &mut TestAppContext) {
    let (view, cx) = with_card(cx);
    view.read_with(cx, |this, _| assert!(this.repeat_handles().is_empty()));
    cx.simulate_keystrokes(&format!("{}-shift-d", md()));
    let made = grid(&view, cx);
    assert_eq!((made.across, made.count), (2, 4));

    let from = handle(&view, cx, true);
    let to = point(from.x + px(2. * 236. - 30.), from.y);
    let keys = Modifiers::default();
    cx.simulate_mouse_move(from, None, keys);
    cx.simulate_mouse_down(from, MouseButton::Left, keys);
    cx.simulate_mouse_move(point(from.x + px(230.), from.y), MouseButton::Left, keys);
    assert_eq!(grid(&view, cx).count, 6, "copies show while the drag goes on");
    cx.simulate_mouse_move(to, MouseButton::Left, keys);
    cx.simulate_mouse_up(to, MouseButton::Left, keys);
    assert_eq!((grid(&view, cx).across, grid(&view, cx).count), (4, 8));
    cx.simulate_keystrokes(&format!("{}-z", md()));
    assert_eq!(grid(&view, cx).count, 4, "a drag is one step");

    let from = handle(&view, cx, false);
    cx.simulate_mouse_move(from, None, keys);
    cx.simulate_mouse_down(from, MouseButton::Left, keys);
    cx.simulate_mouse_move(point(from.x, from.y + px(300.)), MouseButton::Left, keys);
    assert_eq!(grid(&view, cx).down(), 3);
    cx.simulate_keystrokes("escape");
    assert_eq!(grid(&view, cx).count, 4, "Escape takes the copies back");
    cx.simulate_mouse_up(from, MouseButton::Left, keys);
    cx.simulate_mouse_move(from, None, keys);
    cx.simulate_mouse_down(from, MouseButton::Left, keys);
    cx.simulate_mouse_move(point(from.x, from.y - px(300.)), MouseButton::Left, keys);
    cx.simulate_mouse_up(from, MouseButton::Left, keys);
    assert_eq!((grid(&view, cx).across, grid(&view, cx).count), (2, 2), "dragging back takes copies away");
}

#[gpui::test]
fn the_panel_sets_copies(cx: &mut TestAppContext) {
    let (view, cx) = with_card(cx);
    view.update(cx, |this, cx| {
        let ids = this.ed.selection().to_vec();
        this.make_repeat(&ids, cx);
        this.set_exact(Exact::Across, 4., cx);
    });
    assert_eq!((grid(&view, cx).across, grid(&view, cx).count), (4, 4), "the same copies in one line");
    view.update(cx, |this, cx| this.set_exact(Exact::Down, 3., cx));
    assert_eq!(grid(&view, cx).count, 12);
    assert!(cx.debug_bounds("label-Exact(Across)").is_some() && cx.debug_bounds("fill-data").is_some());
}

#[gpui::test]
fn a_pasted_table_fills_the_grid(cx: &mut TestAppContext) {
    let (view, cx) = with_card(cx);
    cx.simulate_keystrokes(&format!("{}-shift-d", md()));
    cx.write_to_clipboard(ClipboardItem::new_string("Name\tPrice\nTea\t$3\nRice\t$2\nFigs\t$6".into()));
    cx.simulate_keystrokes(&format!("{}-v", md()));
    cx.run_until_parked();
    view.read_with(cx, |this, _| {
        assert!(matches!(this.dialog, Some(Dialog::Extra(ExtraSheet::Data))));
        assert_eq!(this.extra.data.sources, [Source::Keep, Source::Column(0), Source::Keep, Source::Column(1)]);
    });
    // The city gets sample words, and every row one copy.
    press_at(cx, "data-slot-2");
    press_at(cx, "data-2-cities");
    press_at(cx, "data-each");
    press_at(cx, "data-fill");
    view.read_with(cx, |this, _| assert!(this.dialog.is_none(), "{:?}", this.toast.as_ref().map(|t| &t.text)));
    assert_eq!(contents(&view, cx, "Name"), ["Tea", "Rice", "Figs"]);
    assert_eq!(contents(&view, cx, "Price"), ["$3", "$2", "$6"]);
    assert_eq!(contents(&view, cx, "City"), ["Lisbon", "Nairobi", "Kyoto"]);
    cx.simulate_keystrokes(&format!("{}-z", md()));
    assert_eq!(contents(&view, cx, "Name"), ["Name"; 4], "filling is one step");
}

#[gpui::test]
fn a_file_fills_pictures_that_lie_next_to_it(cx: &mut TestAppContext) {
    let folder = home().join("data");
    std::fs::create_dir_all(&folder).unwrap();
    image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 90, 40, 255])).save(folder.join("tea.png")).unwrap();
    std::fs::write(folder.join("shop.csv"), "name,photo\nTea,tea.png\nRice,../rice.png\n").unwrap();
    let (view, cx) = with_card(cx);
    cx.simulate_keystrokes(&format!("{}-alt-d", md()));
    view.update(cx, |this, cx| this.data_file(&folder.join("shop.csv"), cx));
    press_at(cx, "data-each");
    press_at(cx, "data-fill");
    assert_eq!(contents(&view, cx, "Name"), ["Tea", "Rice"]);
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.doc.images.len(), 1);
        assert!(this.toast.as_ref().is_some_and(|t| t.bad && t.text.contains("../rice.png")));
    });
}

#[gpui::test]
fn a_pasted_color_fills_the_selection(cx: &mut TestAppContext) {
    let (view, cx) = with_card(cx);
    let id = only(&view, cx);
    cx.write_to_clipboard(ClipboardItem::new_string("rgb(51, 102, 255)".into()));
    cx.simulate_keystrokes(&format!("{}-v", md()));
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.get(id).unwrap().fills, [Paint::solid(Color::rgb(51, 102, 255))]));
    // Without a selection it is a text, as before.
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes(&format!("{}-v", md()));
    let text = only(&view, cx);
    view.read_with(cx, |this, _| assert!(matches!(this.ed.doc.get(text).unwrap().kind, NodeKind::Text(_))));
}

#[gpui::test]
fn contrast_is_fixed_and_shades_become_variables(cx: &mut TestAppContext) {
    let (view, cx) = with_card(cx);
    view.update(cx, |this, cx| {
        // Tests share the settings, and a dark theme makes new pages dark.
        let page = this.ed.page();
        this.ed.set_page_background(page, Color::rgb(255, 255, 255)).unwrap();
        let id = words(&mut this.ed, "Faint", "Faint", (100., 400.), 16., "C9D4FF");
        this.ed.select([id]);
        cx.notify();
    });
    let id = only(&view, cx);
    view.update(cx, |this, cx| this.open_picker(Target::Fill(0), point(px(500.), px(200.)), cx));
    let ratio = |view: &Entity<Workspace>, cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.ed.legible(id).unwrap().ratio);
    view.read_with(cx, |this, _| {
        let l = this.ed.legible(id).unwrap();
        assert!(l.ratio < 4.5, "{l:?}")
    });
    press_at(cx, "fix-AA");
    assert!((4.5..5.).contains(&ratio(&view, cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("fix-AA").is_none(), "it passes now");
    press_at(cx, "shade-9");
    assert!(ratio(&view, cx) > 7.);
    press_at(cx, "shades-save");
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.doc.variables.len(), 11);
        assert!(this.ed.doc.variables.values().all(|v| v.name.starts_with("Blue/")));
    });
}

#[gpui::test]
fn the_canvas_can_be_seen_without_a_color(cx: &mut TestAppContext) {
    let (view, cx) = with_card(cx);
    let before = view.read_with(cx, |this, _| this.ed.state());
    cx.update(|window, cx| view.update(cx, |this, cx| this.run(Cmd::Extra(ExtraCmd::See(Vision::NoGreen)), window, cx)));
    cx.run_until_parked();
    view.read_with(cx, |this, _| {
        assert!(this.is_on(Cmd::Extra(ExtraCmd::See(Vision::NoGreen))) && this.tiles.vision == Vision::NoGreen);
        assert_eq!(this.ed.state(), before, "the design stays as it is");
    });
}

fn product(this: &mut Workspace) -> NodeId {
    let picture = image::RgbaImage::from_fn(400, 300, |x, y| {
        let d = ((x as f32 - 200.) / 1.1).hypot(y as f32 - 150.);
        let light = 1. - (x + y) as f32 / 1400.;
        if d > 110. {
            image::Rgba([244, 244, 246, 255])
        } else if d < 45. {
            image::Rgba([(250. * light) as u8, (200. * light) as u8, (90. * light) as u8, 255])
        } else {
            image::Rgba([(220. * light) as u8, (70. * light) as u8, (60. * light) as u8, 255])
        }
    });
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let page = this.ed.page();
    this.ed.insert_image(png.into_inner(), "Plate", page, Vec2::new(100., 100.)).unwrap()
}

#[gpui::test]
fn a_plain_background_is_removed_in_one_step(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_resize(size(px(1400.), px(1500.)));
    let id = view.update(cx, |this, cx| {
        cx.notify();
        product(this)
    });
    let fill = |view: &Entity<Workspace>, cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.ed.doc.get(id).unwrap().fills.clone());
    let before = fill(&view, cx);
    press_at(cx, "cut-out");
    cx.run_until_parked();
    assert_ne!(fill(&view, cx), before);
    assert!(cx.debug_bounds("picture-color-0").is_some(), "its colors are shown");
    press_at(cx, "picture-colors-save");
    view.read_with(cx, |this, _| assert!(this.ed.doc.variables.values().any(|v| v.name == "Picture/1")));
    press(cx, "z");
    press(cx, "z");
    assert_eq!(fill(&view, cx), before);
}

#[gpui::test]
fn a_section_holds_frames_and_shows_its_name(cx: &mut TestAppContext) {
    let (view, cx) = with_card(cx);
    let card = only(&view, cx);
    cx.simulate_keystrokes(&format!("{}-alt-shift-g", md()));
    let section = only(&view, cx);
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.doc.get(card).unwrap().parent, Some(section));
        assert_eq!(this.labelled().iter().map(|l| l.0).collect::<Vec<_>>(), [section, card]);
    });
    // A click on a frame in it takes the frame.
    cx.simulate_keystrokes("escape");
    click(&view, cx, 210., 150.);
    let taken = only(&view, cx);
    assert!(taken != section);
}

#[gpui::test]
fn a_number_with_a_sign_changes_each_layer_from_its_own(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_resize(size(px(1400.), px(1500.)));
    let [a, b] = [(100., 60.), (400., 200.)].map(|(x, w)| rectangle(&view, cx, (x, 100.), (x + w, 200.)));
    view.update(cx, |this, cx| {
        this.ed.select([a, b]);
        cx.notify();
    });
    let widths = |view: &Entity<Workspace>, cx: &mut VisualTestContext| view.read_with(cx, |this, _| [a, b].map(|id| this.ed.doc.get(id).unwrap().size.x));
    let enter = |cx: &mut VisualTestContext, text: &str| {
        cx.run_until_parked();
        let field = view.read_with(cx, |this, _| this.fields[&crate::panels::right::Key::Num(crate::panels::right::Prop::W)].0.clone());
        cx.update(|window, cx| field.update(cx, |f, cx| f.edit(window, cx)));
        press(cx, "a");
        cx.simulate_input(text);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    };
    enter(cx, "+20");
    assert_eq!(widths(&view, cx), [80., 220.]);
    enter(cx, "/2");
    assert_eq!(widths(&view, cx), [40., 110.]);
    press(cx, "z");
    assert_eq!(widths(&view, cx), [80., 220.], "one step for all");
    enter(cx, "50*2");
    assert_eq!(widths(&view, cx), [100., 100.]);
}

#[gpui::test]
fn versions_are_kept_and_come_back(cx: &mut TestAppContext) {
    let path = home().join("history.vouydesign");
    let _ = std::fs::remove_file(&path);
    let (view, cx) = blank(cx);
    cx.simulate_keystrokes(&format!("{}-alt-y", md()));
    view.read_with(cx, |this, _| assert!(this.dialog.is_none(), "a design without a file has none"));
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    view.update(cx, |this, cx| this.save_to(path.clone(), false, cx));
    cx.run_until_parked();
    let count = |view: &Entity<Workspace>, cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.versions().unwrap().list().len());
    assert_eq!(count(&view, cx), 1, "the first save keeps one");
    press(cx, "s");
    cx.run_until_parked();
    assert_eq!(count(&view, cx), 1, "the next one is too soon");

    cx.simulate_keystrokes("delete");
    cx.simulate_keystrokes(&format!("{}-alt-y", md()));
    cx.simulate_input("Empty page");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert_eq!(this.extra.history.list.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["Empty page", ""]));
    press_at(cx, "version-open-1");
    view.read_with(cx, |this, _| assert!(this.dialog.is_none() && this.ed.doc.get(id).is_some()));
    view.read_with(cx, |this, _| assert!(this.ed.is_dirty(), "the file does not hold the earlier version"));
    press(cx, "z");
    view.read_with(cx, |this, _| assert!(this.ed.doc.get(id).is_none(), "undo brings back what was there"));

    cx.simulate_keystrokes(&format!("{}-alt-y", md()));
    press_at(cx, "version-delete-1");
    assert_eq!(count(&view, cx), 2, "it asks first");
    press_at(cx, "version-delete-1");
    assert_eq!(count(&view, cx), 1);
}

#[test]
fn pictures_of_extras() {
    use vouy_design_core::prefs::ThemeChoice::{self, Dark, Light};
    let Some(dir) = std::env::var_os("VOUY_DESIGN_SHOTS").map(|d| PathBuf::from(d).join("extra")) else { return };
    std::fs::create_dir_all(&dir).unwrap();
    home();
    type Setup = fn(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>);
    const SHOP: &str =
        "Name,City,Price\nTea house,Kyoto,$34\nRice bowl,Seoul,$12\nFig tart,Porto,$9\nMint soda,Amman,$5\nOlive bread,Lima,$7\nPlum jam,Oslo,$11";
    fn filled(this: &mut Workspace, cx: &mut gpui::Context<Workspace>) {
        let id = card(&mut this.ed);
        this.make_repeat(&[id], cx);
        this.toast = None;
        this.show_data(cx);
        this.take_data(SHOP, "shop.csv".into(), None, cx);
        this.extra.data.one_each = true;
        this.set_exact(Exact::Across, 3., cx);
    }
    fn flow(this: &mut Workspace, line: ArrowLine) {
        let page = this.ed.page();
        let steps = [("Welcome", 0., 0.), ("Sign in", 280., 0.), ("New account", 280., 330.), ("Home", 560., 130.)];
        let made = steps.map(|(name, x, y)| {
            let id = this.ed.insert(Node::frame(NodeId(0), Rect::new(x, y, 160., 240.)), page, None).unwrap();
            this.ed.rename(id, name).unwrap();
            this.ed.edit_nodes(&[id], |n| n.corner_radii = [16.; 4]).unwrap();
            paint(&mut this.ed, id, "FFFFFF");
            words(&mut this.ed, name, name, (x + 20., y + 24.), 18., "111318");
            id
        });
        let look = |label: &str| ArrowLook { line: Some(line), label: Some(label.into()), ..Default::default() };
        this.ed.join_layers(&[made[0], made[1]], &look("")).unwrap();
        this.ed.join_layers(&[made[0], made[2]], &look("No account")).unwrap();
        this.ed.join_layers(&[made[2], made[3]], &look("")).unwrap();
        this.ed.join_layers(&[made[1], made[3]], &look("Signed in")).unwrap();
        let last = this.ed.selection().to_vec();
        let section = this.ed.section_around(&this.ed.page_node().children.clone()).unwrap();
        this.ed.rename(section, "Sign in flow").unwrap();
        if line == ArrowLine::Elbowed {
            this.ed.select(last);
        }
    }
    fn older(this: &mut Workspace) -> PathBuf {
        let id = card(&mut this.ed);
        let path = home().join("older.vouydesign");
        std::fs::write(&path, vouy_design_core::file::encode(&this.ed.doc).unwrap()).unwrap();
        this.ed.rename(id, "Tea house").unwrap();
        paint(&mut this.ed, id, "E9F5EC");
        path
    }
    let shots: [(&str, ThemeChoice, (f32, f32), Setup); 16] = [
        ("compare", Light, (1360., 900.), |this, _, cx| {
            let path = older(this);
            this.compare_picked(path, false, cx);
        }),
        ("merge", Dark, (1360., 900.), |this, _, cx| {
            let path = older(this);
            this.compare_picked(path, true, cx);
        }),
        ("tokens-out", Light, (1360., 900.), |this, _, cx| {
            card(&mut this.ed);
            let c = this.ed.add_variable_collection("Brand").unwrap();
            for (name, hex) in [("ink", "18181B"), ("sun", "FFB454"), ("mist", "F3F1EC")] {
                this.ed.add_variable(&c, name, VariableKind::Color, Some(VariableValue::Color(Color::from_hex(hex).unwrap()))).unwrap();
            }
            this.show_tokens_out(cx);
        }),
        ("tokens-in", Dark, (1360., 900.), |this, _, cx| {
            card(&mut this.ed);
            let path = home().join("brand.css");
            std::fs::write(&path, ":root{--ink:#18181B;--sun:#FFB454;--gap:12px}").unwrap();
            this.tokens_file(&path, cx);
        }),
        ("recreate", Light, (1360., 900.), |this, _, cx| {
            if let Some(path) = std::env::var_os("VOUY_DESIGN_RECREATED") {
                this.load(&PathBuf::from(path), cx);
                let frame = this.ed.page_node().children[0];
                this.ed.select([frame]);
                this.flip_original(cx);
            }
        }),
        ("arrows", Light, (1360., 900.), |this, _, _| flow(this, ArrowLine::Elbowed)),
        ("arrows-dark", Dark, (1100., 800.), |this, _, _| flow(this, ArrowLine::Curved)),
        ("picture", Light, (1360., 900.), |this, _, cx| {
            product(this);
            this.remove_backdrop(cx);
        }),
        ("versions", Dark, (1360., 900.), |this, window, cx| {
            card(&mut this.ed);
            let path = home().join("shots.vouydesign");
            let _ = std::fs::remove_file(&path);
            this.save_to(path, false, cx);
            this.show_versions(window, cx);
            this.name_version(cx);
        }),
        ("grid", Light, (1360., 900.), |this, window, cx| {
            filled(this, cx);
            this.fill_now(window, cx);
        }),
        ("grid-dark", Dark, (1360., 900.), |this, window, cx| {
            filled(this, cx);
            this.fill_now(window, cx);
        }),
        ("data", Light, (1360., 900.), |this, _, cx| filled(this, cx)),
        ("data-open", Dark, (1100., 800.), |this, _, cx| {
            filled(this, cx);
            this.set_source(2, Source::Sample(Sample::Cities), cx);
            this.open_slot(2);
        }),
        ("data-empty", Light, (900., 700.), |this, _, cx| {
            card(&mut this.ed);
            this.show_data(cx);
        }),
        ("contrast", Light, (1360., 900.), |this, _, cx| {
            let id = card(&mut this.ed);
            let city = this.ed.doc.get(id).unwrap().children[2];
            this.ed.select([city]);
            this.open_picker(Target::Fill(0), point(px(1200.), px(420.)), cx);
        }),
        ("contrast-dark", Dark, (1360., 900.), |this, _, cx| {
            let id = card(&mut this.ed);
            let city = this.ed.doc.get(id).unwrap().children[2];
            this.ed.select([city]);
            this.open_picker(Target::Fill(0), point(px(1200.), px(420.)), cx);
            this.see_as(Vision::NoGreen, cx);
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
        cx.update_window(window.into(), |view, window, cx| {
            view.downcast::<Workspace>().unwrap().update(cx, |this, cx| {
                crate::theme::Theme::apply(theme, cx);
                this.ed = crate::workspace::blank(cx);
                this.tiles.reset();
                this.prefs = vouy_design_core::prefs::Prefs { theme, ..Default::default() };
                setup(this, window, cx);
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
fn arrows_join_layers_and_their_ends_can_be_dragged(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.simulate_resize(size(px(1400.), px(1500.)));
    let [a, b, c] = [(100., 100.), (400., 100.), (400., 400.)].map(|at| rectangle(&view, cx, at, (at.0 + 100., at.1 + 80.)));
    view.update(cx, |this, _| this.ed.select([b, a]));
    cx.simulate_keystrokes("shift-l");
    let arrow = only(&view, cx);
    let ends = |view: &Entity<Workspace>, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| {
            let c = this.ed.arrow_of(arrow).unwrap();
            (c.start.node, c.end.node, c.end.point)
        })
    };
    assert_eq!((ends(&view, cx).0, ends(&view, cx).1), (Some(b), Some(a)), "from the first that was selected");

    let keys = Modifiers::default();
    let grip = |view: &Entity<Workspace>, cx: &mut VisualTestContext| {
        let p = ends(view, cx).2;
        at(view, cx, p.x, p.y)
    };
    let (from, to) = (grip(&view, cx), at(&view, cx, 450., 440.));
    cx.simulate_mouse_move(from, None, keys);
    cx.simulate_mouse_down(from, MouseButton::Left, keys);
    cx.simulate_mouse_move(to, MouseButton::Left, keys);
    assert_eq!(ends(&view, cx).1, Some(c));
    cx.simulate_keystrokes("escape");
    assert_eq!(ends(&view, cx).1, Some(a));
    cx.simulate_mouse_up(to, MouseButton::Left, keys);
    let from = grip(&view, cx);
    cx.simulate_mouse_move(from, None, keys);
    cx.simulate_mouse_down(from, MouseButton::Left, keys);
    let free = at(&view, cx, 300., 300.);
    cx.simulate_mouse_move(free, MouseButton::Left, keys);
    assert_eq!(ends(&view, cx).1, None);
    cx.simulate_mouse_move(to, MouseButton::Left, keys);
    cx.simulate_mouse_up(to, MouseButton::Left, keys);
    assert_eq!(ends(&view, cx).1, Some(c));

    press_at(cx, "turn-arrow");
    assert_eq!(ends(&view, cx).0, Some(c));
    press_at(cx, "arrow-line-1");
    press_at(cx, "arrow-label");
    cx.simulate_input("Next");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |this, _| assert_eq!(this.ed.arrow_of(arrow).unwrap().label.as_ref().unwrap().content, "Next"));

    // It follows a layer while that is dragged.
    let before = ends(&view, cx).2;
    cx.simulate_keystrokes("escape");
    drag(&view, cx, (450., 140.), (650., 140.), keys);
    let after = ends(&view, cx).2;
    assert!((after.x - before.x - 200.).abs() < 1., "{before:?} {after:?}");
    // A click on the line takes the arrow, one beside it does not.
    let mid = view.read_with(cx, |this, _| {
        let c = this.ed.arrow_of(arrow).unwrap();
        ((c.start.point.x + c.end.point.x) / 2., (c.start.point.y + c.end.point.y) / 2.)
    });
    click(&view, cx, mid.0 + 60., mid.1 + 4.);
    assert_ne!(view.read_with(cx, |this, _| this.ed.selection().to_vec()), [arrow]);
    click(&view, cx, mid.0, mid.1);
    assert_eq!(only(&view, cx), arrow);
}
