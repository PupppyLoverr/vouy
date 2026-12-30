//! Pictures of every screen at three widths, in both themes, for checking the layout by eye.

use gpui::{point, px, size};
use vouy_design_core::doc::{AutoLayout, Vec2};
use vouy_design_core::prefs::ThemeChoice;

use super::*;
use crate::overlays::menus::Menu;
use crate::panels::left::LeftTab;
use crate::panels::right::RightTab;

type Setup = fn(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>);

fn pick(this: &mut Workspace, name: &str) {
    let id = named(this, name);
    this.ed.select([id]);
}

const SCREENS: [(&str, Setup); 18] = [
    ("home", |this, _, cx| this.show_home(cx)),
    ("page", |this, _, _| {
        poster(this);
        this.ed.select([]);
    }),
    ("shape", |this, _, _| {
        poster(this);
        pick(this, "Hill");
    }),
    ("layout", |this, _, _| {
        poster(this);
        let tablet = named(this, "Tablet");
        this.ed.set_auto_layout(tablet, Some(AutoLayout::default())).unwrap();
        this.ed.select([tablet]);
    }),
    ("text", |this, _, _| {
        poster(this);
        let text = this.ed.doc.nodes.values().find(|n| matches!(&n.kind, NodeKind::Text(t) if t.content == "Evening walk")).unwrap().id;
        this.ed.select([text]);
    }),
    ("many", |this, _, _| {
        poster(this);
        let ids = [named(this, "Hill"), named(this, "Pond")];
        this.ed.select(ids);
    }),
    ("prototype", |this, window, cx| {
        poster(this);
        pick(this, "Phone");
        this.run(Cmd::RightTab(RightTab::Prototype), window, cx);
    }),
    ("inspect", |this, window, cx| {
        poster(this);
        pick(this, "Hill");
        this.run(Cmd::RightTab(RightTab::Inspect), window, cx);
    }),
    ("assets", |this, window, cx| {
        poster(this);
        for name in ["Phone", "Pond"] {
            let id = named(this, name);
            this.ed.create_component(id).unwrap();
        }
        this.run(Cmd::Tab(LeftTab::Assets), window, cx);
    }),
    ("variables", |this, window, cx| {
        poster(this);
        this.run(Cmd::Tab(LeftTab::Variables), window, cx);
    }),
    ("find", |this, window, cx| {
        poster(this);
        this.run(Cmd::Tab(LeftTab::Find), window, cx);
    }),
    ("comments", |this, window, cx| {
        poster(this);
        this.run(Cmd::Tab(LeftTab::Comments), window, cx);
    }),
    ("export", |this, window, cx| {
        poster(this);
        this.show_export(window, cx);
    }),
    ("shortcuts", |this, window, cx| {
        poster(this);
        this.run(Cmd::Shortcuts, window, cx);
    }),
    ("palette", |this, window, cx| {
        poster(this);
        this.open_finder(window, cx);
    }),
    ("about", |this, window, cx| {
        poster(this);
        this.run(Cmd::About, window, cx);
    }),
    ("picker", |this, _, cx| {
        poster(this);
        pick(this, "Hill");
        this.open_picker(crate::overlays::picker::Target::Fill(0), point(px(600.), px(200.)), cx);
    }),
    ("menu", |this, _, _| {
        poster(this);
        this.menu = Some((Menu::Canvas(Vec2::new(100., 100.)), point(px(400.), px(200.))));
    }),
];

/// `VOUY_DESIGN_SWEEP` names the folder. `VOUY_DESIGN_SWEEP_ONLY` lists screens, separated by commas.
#[test]
fn screens_at_three_widths() {
    let Some(dir) = std::env::var_os("VOUY_DESIGN_SWEEP").map(PathBuf::from) else { return };
    let only = std::env::var("VOUY_DESIGN_SWEEP_ONLY").unwrap_or_default();
    home();
    std::fs::create_dir_all(&dir).unwrap();
    let mut cx = gpui::HeadlessAppContext::with_platform(
        std::sync::Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("fallback")),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(crate::start);
    recent_files();
    for (name, setup) in SCREENS.into_iter().filter(|(n, _)| only.is_empty() || only.split(',').any(|o| o == *n)) {
        for (w, h) in [(900., 700.), (1360., 850.), (1920., 1080.)] {
            for (theme, mode) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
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
                for _ in 0..15 {
                    std::thread::sleep(std::time::Duration::from_millis(16));
                    cx.advance_clock(std::time::Duration::from_millis(40));
                    cx.update_window(window.into(), |_, window, _| window.refresh()).unwrap();
                    cx.run_until_parked();
                }
                cx.capture_screenshot(window.into()).unwrap().save(dir.join(format!("{name}-{w}-{mode}.png"))).unwrap();
                cx.update_window(window.into(), |_, window, _| window.remove_window()).unwrap();
            }
        }
    }
}
