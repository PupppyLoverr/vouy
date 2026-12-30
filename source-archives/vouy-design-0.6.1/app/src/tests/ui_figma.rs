//! Pasting from Figma, and the dialog for a folder of files.

use gpui::{ClipboardItem, ExternalPaths, FileDropEvent};
use vouy_design_core::folder::Outcome;

use super::shell::press_at;
use super::*;
use crate::figma::folder::Step;
use crate::figma::paste::FAKE;

const LAYERS: &str = r#"{"name": "x", "document": {"id": "0:0", "type": "DOCUMENT", "children": [{"id": "0:1", "type": "CANVAS", "name": "Home", "children": [
    {"id": "1:1", "type": "RECTANGLE", "name": "Box", "size": {"x": 30, "y": 20}}, {"id": "1:2", "type": "WIDGET", "name": "W"}]}]}}"#;

fn base64(bytes: &[u8]) -> String {
    const ALL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let part = |c: &[u8]| {
        let n = c.iter().fold(0_u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - c.len()));
        (0..4).map(|i| if i > c.len() { '=' } else { ALL[(n >> (18 - 6 * i) & 63) as usize] as char }).collect::<String>()
    };
    bytes.chunks(3).map(part).collect()
}

fn html(content: &str) -> String {
    format!("<meta charset='utf-8'><div><span data-buffer=\"<!--(figma){}(/figma)-->\"></span></div>", base64(content.as_bytes()))
}

#[track_caller]
fn wait(view: &Entity<Workspace>, cx: &mut VisualTestContext, done: impl Fn(&Workspace) -> bool) {
    for _ in 0..500 {
        cx.run_until_parked();
        if view.read_with(cx, |this, _| done(this)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("waited too long, {:?}", view.read_with(cx, |this, _| (layers(this), this.toast.as_ref().map(|t| t.text.clone()))));
}

fn layers(this: &Workspace) -> usize {
    this.ed.page_node().children.len()
}

/// The dialog as it is before the work, or with its report.
pub fn show(this: &mut Workspace, over: bool, cx: &mut gpui::Context<Workspace>) {
    let from = home().join("pictures");
    std::fs::create_dir_all(&from).unwrap();
    for name in ["Landing page.fig", "Broken.fig", "Checkout.fig"] {
        std::fs::write(from.join(name), if name == "Broken.fig" { "nonsense" } else { LAYERS }).unwrap();
    }
    this.folder_picked(from, cx);
    if let Some(Dialog::Folder(job)) = &mut this.dialog
        && over
    {
        job.step = Step::Over(std::sync::Arc::new(vouy_design_core::folder::run(&job.jobs, |_, _| true)));
    }
}

#[gpui::test]
fn layers_copied_in_figma_are_pasted_where_one_looks(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    // Figma puts the words of the texts beside the HTML, and those are not what is wanted.
    cx.write_to_clipboard(ClipboardItem::new_string("Words".into()));
    FAKE.with(|f| *f.borrow_mut() = Some(html(LAYERS)));
    cx.simulate_keystrokes("ctrl-v");
    wait(&view, cx, |this| layers(this) > 0);
    view.update(cx, |this, _| {
        let node = &this.ed.doc.nodes[&this.ed.page_node().children[0]];
        assert_eq!(node.name, "Box");
        let (mid, b) = (this.middle(), node.transform);
        assert!((b.tx + 15. - mid.x).abs() < 1. && (b.ty + 10. - mid.y).abs() < 1., "{b:?} {mid:?}");
        assert!(this.toast.as_ref().is_some_and(|t| !t.bad && t.text.starts_with("Pasted 1 layer from Figma. Not everything")));
        assert!(this.file.notes.as_ref().is_some_and(|n| n.pasted && n.notes.iter().any(|n| n.contains("1 plugin widget was left out."))));
        assert!(this.can(Cmd::ImportNotes) && this.file.source.is_none());
        this.ed.undo().unwrap();
        assert!(layers(this) == 0 && !this.ed.can_undo(), "it is one step");
    });
    // The app's own layers win over HTML that is left from before.
    let id = rectangle(&view, cx, (100., 100.), (200., 200.));
    view.update(cx, |this, cx| assert!(this.copy(&[id], cx)));
    cx.simulate_keystrokes("ctrl-v");
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!(layers(this) == 2 && !this.ed.doc.nodes.values().any(|n| n.name == "Box")));
}

#[gpui::test]
fn copied_layers_arrive_as_text_and_as_a_dropped_page(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    cx.write_to_clipboard(ClipboardItem::new_string(html(LAYERS)));
    cx.simulate_keystrokes("ctrl-v");
    wait(&view, cx, |this| layers(this) == 1);
    let (good, bad) = (home().join("copied.html"), home().join("plain.htm"));
    std::fs::write(&good, html(LAYERS)).unwrap();
    std::fs::write(&bad, "<script>1</script>").unwrap();
    let drop = |path: &PathBuf, cx: &mut VisualTestContext| {
        let position = at(&view, cx, 300., 200.);
        // Right after a key, gpui takes no drop until the mouse moves.
        cx.simulate_mouse_move(position, None, Modifiers::default());
        cx.simulate_event(FileDropEvent::Entered { position, paths: ExternalPaths(vec![path.clone()].into()) });
        cx.simulate_event(FileDropEvent::Submit { position });
    };
    drop(&good, cx);
    wait(&view, cx, |this| layers(this) == 2);
    let windows = cx.windows().len();
    drop(&bad, cx);
    // Without copied layers it is a web page, which opens in a window of its own next to a changed design.
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), windows + 1);
    cx.write_to_clipboard(ClipboardItem::new_string(html("nonsense")));
    cx.simulate_keystrokes("ctrl-v");
    wait(&view, cx, |this| this.toast.as_ref().is_some_and(|t| t.bad && t.text.contains("were not pasted")));
    view.read_with(cx, |this, _| assert_eq!(layers(this), 2));
}

#[gpui::test]
fn a_folder_is_converted_in_the_dialog(cx: &mut TestAppContext) {
    let (view, cx) = blank(cx);
    let from = home().join("moving");
    std::fs::create_dir_all(from.join("empty")).unwrap();
    for name in ["a.fig", "b.fig", "c.fig"] {
        std::fs::write(from.join(name), if name == "b.fig" { "nonsense" } else { LAYERS }).unwrap();
    }
    view.update(cx, |this, cx| this.folder_picked(from.join("empty"), cx));
    view.read_with(cx, |this, _| assert!(this.dialog.is_none() && this.toast.as_ref().is_some_and(|t| t.bad)));

    view.update(cx, |this, cx| {
        this.folder_picked(from.clone(), cx);
        this.folder_out_picked(from.join("out"), cx);
    });
    press_at(cx, "folder-go");
    let over = |this: &Workspace| matches!(&this.dialog, Some(Dialog::Folder(job)) if matches!(job.step, Step::Over(_)));
    wait(&view, cx, over);
    view.read_with(cx, |this, _| {
        let Some(Dialog::Folder(job)) = &this.dialog else { panic!() };
        let Step::Over(report) = &job.step else { panic!() };
        let kinds: Vec<bool> = report.done.iter().map(|d| matches!(d.outcome, Outcome::Made(_))).collect();
        assert_eq!((kinds, report.left), (vec![true, false, true], 0));
    });
    assert_eq!(file::load(&from.join("out/c.vouydesign")).unwrap().doc.name, "c");
    press_at(cx, "folder-copy");
    let copied = cx.read_from_clipboard().and_then(|c| c.text()).unwrap();
    assert!(copied.contains("b.fig was not converted.\n- That is not a Figma file.") && copied.contains("plugin widget"), "{copied}");
    press_at(cx, "folder-ok");
    view.read_with(cx, |this, _| assert!(this.dialog.is_none()));

    // Closing the dialog while it works stops it, and what is there already stays.
    std::fs::remove_dir_all(from.join("out")).unwrap();
    view.update(cx, |this, cx| {
        this.folder_picked(from.clone(), cx);
        this.folder_out_picked(from.join("out"), cx);
    });
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.confirm_folder(window, cx);
            assert!(matches!(&this.dialog, Some(Dialog::Folder(job)) if job.running()));
            this.close_dialog(window, cx);
        })
    });
    wait(&view, cx, |this| this.toast.as_ref().is_some_and(|t| t.text.contains("Not reached: 3 files.")));
    assert!(!from.join("out").exists() && from.join("a.fig").exists());
}
