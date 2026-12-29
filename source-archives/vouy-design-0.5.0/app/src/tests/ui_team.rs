//! Plugins and editing together, through the window.

use vouy_design_core::Editor;
use vouy_design_core::live::Guest;
use vouy_design_core::plugins::script::{Limits, Program};

use super::*;
use crate::extra::ExtraCmd;
use crate::extra::live::Line;
use crate::overlays::dialogs::Ask;

fn run(view: &Entity<Workspace>, cx: &mut VisualTestContext, cmd: ExtraCmd) {
    view.update_in(cx, |this, window, cx| this.run(Cmd::Extra(cmd), window, cx));
    cx.run_until_parked();
}

#[gpui::test]
fn a_plugin_is_added_run_undone_and_removed(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let dir = std::env::temp_dir().join(format!("vouy-plugins-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("dots.vouyplugin");
    std::fs::write(&script, "// name: Dots\nfor i in range(3) { add({kind: 'ellipse', x: i * 20, w: 10, h: 10}); }").unwrap();
    view.update(cx, |this, _| this.extra.plugin_folder = Some(dir.join("installed")));
    run(&view, cx, ExtraCmd::Plugins);
    view.update_in(cx, |this, window, cx| {
        this.picked(Ask::Plugin, vec![script.clone()], window, cx);
        assert_eq!(this.extra.plugins.list.len(), 1);
        this.run_plugin("dots", cx);
        assert_eq!(this.ed.page_node().children.len(), 3);
        assert!(this.extra.plugins.output.iter().any(|l| l.contains("Undo")));
    });
    cx.run_until_parked();
    view.update_in(cx, |this, window, cx| {
        this.close_dialog(window, cx);
        this.run(Cmd::Undo, window, cx);
        assert!(this.ed.page_node().children.is_empty());
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
fn sharing_starts_only_when_asked_and_a_guest_edits_the_window(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    run(&view, cx, ExtraCmd::Live);
    view.read_with(cx, |this, _| assert!(this.extra.live.session.is_none()));
    let code = view.update_in(cx, |this, window, cx| {
        this.join_typed(window, cx);
        assert!(this.extra.live.session.is_none(), "an empty code joins nothing");
        this.start_sharing(cx);
        match this.extra.live.session.as_ref().map(|s| &s.line) {
            Some(Line::Host(host)) => host.code.clone(),
            _ => panic!("sharing did not start"),
        }
    });
    let joining = std::thread::spawn(move || Guest::join(&code));
    let tick = |cx: &mut VisualTestContext| {
        view.update(cx, |this, cx| this.live_tick(cx));
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    for _ in 0..3000 {
        if joining.is_finished() {
            break;
        }
        tick(cx);
    }
    let (mut guest, doc) = joining.join().unwrap().unwrap();
    let mut other = Editor::open(doc);
    let program = Program::parse("add({kind: 'ellipse', name: 'from the guest'});").unwrap();
    other.run_plugin(&program, None, Limits::default()).unwrap();
    for _ in 0..3000 {
        guest.poll(&mut other);
        tick(cx);
        if view.read_with(cx, |this, _| !this.ed.page_node().children.is_empty()) {
            break;
        }
    }
    view.update(cx, |this, cx| {
        assert_eq!(this.ed.page_node().children.len(), 1);
        this.stop_live(cx);
        assert!(this.extra.live.session.is_none());
    });
}
