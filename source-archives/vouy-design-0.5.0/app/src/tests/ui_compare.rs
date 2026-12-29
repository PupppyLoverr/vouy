//! Comparing a design with a file or a version, and merging a file.

use gpui::Bounds;
use vouy_design_core::doc::*;
use vouy_design_core::merge::Side;
use vouy_design_core::{Editor, file};

use super::*;
use crate::extra::ExtraSheet;
use crate::overlays::dialogs::Dialog;

fn press_at(cx: &mut VisualTestContext, name: &'static str) {
    cx.run_until_parked();
    let bounds: Bounds<Pixels> = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not on screen"));
    cx.simulate_mouse_move(bounds.center(), None, Modifiers::default());
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

/// Pictures and comparisons are made on threads of their own.
fn wait(cx: &mut VisualTestContext, view: &Entity<Workspace>, done: impl Fn(&Workspace) -> bool) {
    for _ in 0..200 {
        cx.run_until_parked();
        if view.read_with(cx, |this, _| done(this)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("it never came");
}

fn sheet(this: &Workspace, wanted: ExtraSheet) -> bool {
    matches!(this.dialog, Some(Dialog::Extra(s)) if s == wanted)
}

#[gpui::test]
fn changes_since_a_file_are_listed_and_lead_to_the_layer(cx: &mut TestAppContext) {
    let path = home().join("compare.vouydesign");
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    view.update(cx, |this, _| {
        std::fs::write(&path, file::encode(&this.ed.doc).unwrap()).unwrap();
        this.ed.rename(id, "Changed").unwrap();
        this.ed.clear_selection();
    });
    view.update(cx, |this, cx| this.compare_picked(path.clone(), false, cx));
    wait(cx, &view, |this| sheet(this, ExtraSheet::Compare));
    view.read_with(cx, |this, _| {
        assert_eq!(this.extra.compare.changes.len(), 1);
        assert_eq!(this.extra.compare.changes[0].layer, Some(id));
    });
    press_at(cx, "change-look-0");
    wait(cx, &view, |this| this.extra.compare.pictures.as_ref().is_some_and(|p| p.iter().all(Option::is_some)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("change-pictures").is_some());
    press_at(cx, "change-0");
    view.read_with(cx, |this, _| assert!(this.dialog.is_none() && this.ed.selection() == [id]));
}

#[gpui::test]
fn a_file_is_merged_as_one_step(cx: &mut TestAppContext) {
    let (mine, theirs) = (home().join("merge-mine.vouydesign"), home().join("merge-theirs.vouydesign"));
    let _ = std::fs::remove_file(&mine);
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    view.update(cx, |this, cx| this.save_to(mine.clone(), false, cx));
    cx.run_until_parked();
    view.update(cx, |this, _| {
        let mut other = Editor::open(this.ed.doc.clone());
        other.rename(id, "Theirs").unwrap();
        other.insert(Node::ellipse(NodeId(0), Rect::new(0., 0., 30., 30.)), other.page(), None).unwrap();
        std::fs::write(&theirs, file::encode(&other.doc).unwrap()).unwrap();
        this.ed.rename(id, "Mine").unwrap();
        this.ed.insert(Node::rectangle(NodeId(0), Rect::new(300., 0., 30., 30.)), this.ed.page(), None).unwrap();
    });
    let layers = |view: &Entity<Workspace>, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| (this.ed.page_node().children.len(), this.ed.doc.get(id).unwrap().name.clone()))
    };
    view.update(cx, |this, cx| this.compare_picked(theirs.clone(), true, cx));
    wait(cx, &view, |this| sheet(this, ExtraSheet::Merge));
    view.read_with(cx, |this, _| {
        let merge = this.extra.compare.merge.as_ref().unwrap();
        assert_eq!((merge.conflicts.len(), merge.conflicts[0].side), (1, Side::Ours));
    });
    assert_eq!(layers(&view, cx), (2, "Mine".into()), "nothing changes before the choice");
    press_at(cx, "side-theirs-0");
    press_at(cx, "merge-take");
    wait(cx, &view, |this| this.dialog.is_none());
    assert_eq!(layers(&view, cx), (3, "Theirs".into()));
    press(cx, "z");
    assert_eq!(layers(&view, cx), (2, "Mine".into()), "one step takes all of it back");
}

#[gpui::test]
fn a_version_is_compared_from_the_list(cx: &mut TestAppContext) {
    let path = home().join("compare-version.vouydesign");
    let _ = std::fs::remove_file(&path);
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    view.update(cx, |this, cx| this.save_to(path.clone(), false, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("delete");
    cx.simulate_keystrokes(&format!("{}-alt-y", md()));
    press_at(cx, "version-compare-0");
    wait(cx, &view, |this| sheet(this, ExtraSheet::Compare));
    view.read_with(cx, |this, _| {
        let c = &this.extra.compare.changes[0];
        assert_eq!((c.what.name(), c.layer), ("removed", Some(id)));
    });
}

#[gpui::test]
fn a_file_from_before_the_last_save_does_not_take_newer_work_back(cx: &mut TestAppContext) {
    let (mine, theirs) = (home().join("merge-newer.vouydesign"), home().join("merge-older.vouydesign"));
    let _ = std::fs::remove_file(&mine);
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    view.update(cx, |this, cx| {
        std::fs::write(&theirs, file::encode(&this.ed.doc).unwrap()).unwrap();
        this.ed.rename(id, "Mine").unwrap();
        this.ed.insert(Node::rectangle(NodeId(0), Rect::new(300., 0., 30., 30.)), this.ed.page(), None).unwrap();
        this.save_to(mine.clone(), false, cx);
    });
    cx.run_until_parked();
    view.update(cx, |this, cx| this.compare_picked(theirs.clone(), true, cx));
    wait(cx, &view, |this| sheet(this, ExtraSheet::Merge));
    view.read_with(cx, |this, _| {
        let asked = &this.extra.compare.merge.as_ref().unwrap().conflicts;
        assert!(asked.iter().any(|c| c.layer == Some(id) && c.ours.contains("Mine") && c.side == Side::Ours), "{asked:?}");
    });
    press_at(cx, "merge-take");
    wait(cx, &view, |this| this.dialog.is_none());
    view.read_with(cx, |this, _| {
        assert_eq!((this.ed.page_node().children.len(), this.ed.doc.get(id).unwrap().name.as_str()), (2, "Mine"));
    });
}

#[gpui::test]
fn every_difference_can_be_asked(cx: &mut TestAppContext) {
    let (mine, theirs) = (home().join("merge-ask.vouydesign"), home().join("merge-asked.vouydesign"));
    let _ = std::fs::remove_file(&mine);
    let (view, cx) = blank(cx);
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    view.update(cx, |this, cx| this.save_to(mine.clone(), false, cx));
    cx.run_until_parked();
    view.update(cx, |this, _| {
        let mut other = Editor::open(this.ed.doc.clone());
        other.rename(id, "Theirs").unwrap();
        std::fs::write(&theirs, file::encode(&other.doc).unwrap()).unwrap();
    });
    view.update(cx, |this, cx| this.compare_picked(theirs.clone(), true, cx));
    wait(cx, &view, |this| sheet(this, ExtraSheet::Merge));
    view.read_with(cx, |this, _| assert!(this.extra.compare.merge.as_ref().unwrap().conflicts.is_empty()));
    press_at(cx, "merge-ask");
    wait(cx, &view, |this| this.extra.compare.merge.as_ref().is_some_and(|m| m.conflicts.len() == 1));
    press_at(cx, "merge-take");
    wait(cx, &view, |this| this.dialog.is_none());
    view.read_with(cx, |this, _| assert_ne!(this.ed.doc.get(id).unwrap().name, "Theirs"));
}
